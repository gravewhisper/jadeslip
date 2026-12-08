use super::seam::{Step, hit, sync_dir};
use super::{Book, CommitReport, FileStamp, Payload, WriterState, no_chapter_file};
use crate::backup::RevertTarget;
use crate::backup::{Original, hash_of};
use crate::book::Reader;
use crate::chapter::decode_and_model;
use crate::history::{
    BlobKey, Chains, Change, DiffPart, Frame, History, Lookup, PointId, PointKind, Pruned, Record,
    RecordIx, RecordKind, Staged, StateAt, Tip, Version, damaged, diff_text, key_of, landed,
    origin_of,
};
use crate::library::now_ms;
use crate::manage::unwrap_links;
use crate::storage::remove_backups;
use crate::zip::{
    Changes, EntryFate, EntryName, NewEntry, Packed, RevertKind, RevertRow, Rewritten, ZipEntry,
    ZipIndex, directory_diff,
};
use crate::{Error, FileHash, Limits};
use std::collections::{BTreeSet, HashMap};
use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::thread::JoinHandle;

const MAX_NAME_CHARS: usize = 200;
const PARALLEL_FROM: usize = 64;
const TEXT_KINDS: [&str; 9] = [
    "xhtml", "html", "htm", "xml", "opf", "ncx", "css", "svg", "txt",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Cause {
    Save,
    Restore(RecordIx),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct HistoryPoint {
    pub id: PointId,
    pub at: u64,
    pub kind: PointKind,
    pub changed: Vec<EntryName>,
    pub label: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PointChanges {
    pub rows: Vec<RevertRow>,
    pub complete: bool,
}

struct Restoring {
    targets: HashMap<EntryName, Option<NewEntry>>,
    spine_delta: i64,
}

impl Changes for Restoring {
    fn take(&mut self, entry: &ZipEntry) -> Result<EntryFate, Error> {
        Ok(match self.targets.remove(&entry.name) {
            Some(Some(new)) => EntryFate::Write(new),
            Some(None) => EntryFate::Drop,
            None => EntryFate::RawCopy,
        })
    }

    fn added(&mut self) -> Vec<NewEntry> {
        let mut added: Vec<NewEntry> = self.targets.drain().filter_map(|(_, new)| new).collect();
        added.sort_by(|a, b| a.name().cmp(b.name()));
        added
    }

    fn spine_delta(&self) -> i64 {
        self.spine_delta
    }
}

fn same_as(entry: Option<&ZipEntry>, packed_crc: u32, packed_inflated: u64) -> bool {
    entry.is_some_and(|entry| entry.crc32 == packed_crc && entry.inflated == packed_inflated)
}

pub(super) fn diffed_names(head: &Reader<File>, new: &Reader<File>) -> Vec<EntryName> {
    directory_diff(new.zip(), head.zip())
        .into_iter()
        .map(|row| row.entry)
        .collect()
}

pub(super) fn rewritten_names(head: &Reader<File>, rewritten: &Rewritten) -> Vec<EntryName> {
    let mut kept = vec![false; head.zip().entries().len()];
    for copy in &rewritten.copied {
        kept[copy.source_ix as usize] = true;
    }
    let written: BTreeSet<&EntryName> = rewritten
        .rewritten
        .iter()
        .map(|entry| &entry.name)
        .collect();
    let mut names: Vec<EntryName> = rewritten
        .rewritten
        .iter()
        .filter(|entry| !same_as(head.zip().entry(&entry.name), entry.crc32, entry.inflated))
        .map(|entry| entry.name.clone())
        .collect();
    names.extend(
        head.zip()
            .entries()
            .iter()
            .zip(kept)
            .filter(|(entry, kept)| !kept && !written.contains(&entry.name))
            .map(|(entry, _)| entry.name.clone()),
    );
    names
}

fn not_placed(error: io::Error) -> Error {
    Error::Book(format!(
        "The new copy of this book could not be put in place. {}",
        crate::plain_io(&error)
    ))
}

fn kept_failed(detail: String) -> Error {
    Error::Book(format!(
        "This book's history could not be kept for the new copy, so it was not replaced. {detail}"
    ))
}

fn detail(error: Error) -> String {
    match error {
        Error::Io(error) => crate::plain_io(&error).to_owned(),
        other => other.user_message(),
    }
}

pub(super) struct Syncing(JoinHandle<(Staged, io::Result<()>)>);

impl Syncing {
    pub(super) fn spawn(staged: Staged) -> Syncing {
        Syncing(std::thread::spawn(move || {
            let synced = staged.sync();
            (staged, synced)
        }))
    }

    pub(super) fn finish(self, history: &mut History) -> Result<(), String> {
        self.0
            .join()
            .map_err(|_| io::Error::other("the history sync stopped"))
            .and_then(|(staged, synced)| history.finish(&staged, synced))
            .map_err(|error| crate::plain_io(&error).to_owned())
    }
}

pub(super) struct Written<'a> {
    pub(super) zip: &'a ZipIndex,
    pub(super) source: &'a File,
}

fn is_text(name: &EntryName) -> bool {
    name.as_str().rsplit_once('.').is_some_and(|(_, kind)| {
        TEXT_KINDS
            .iter()
            .any(|text| kind.eq_ignore_ascii_case(text))
    })
}

fn against_written(
    packed: Packed,
    name: &EntryName,
    written: &Written,
    chains: &Chains,
    limits: &Limits,
) -> Frame {
    let delta = || {
        if !is_text(name) || !chains.room_after(&key_of(&packed)) {
            return None;
        }
        let entry = written.zip.entry(name)?;
        let new = written
            .zip
            .read_packed(written.source, entry, limits)
            .ok()?;
        let base = key_of(&new);
        let base_text = new.unpack(name.as_str()).ok()?;
        let text = packed.clone().unpack(name.as_str()).ok()?;
        Some(Frame::against(&packed, &text, base, &base_text))
    };
    delta().unwrap_or_else(|| Frame::anchored(&packed))
}

fn frames_of(
    head: &Reader<File>,
    written: Option<(&Written, &Chains)>,
    names: &[EntryName],
    limits: &Limits,
) -> Result<Vec<Option<Frame>>, Error> {
    names
        .iter()
        .map(|name| {
            let Some(entry) = head.zip().entry(name) else {
                return Ok(None);
            };
            let packed = head.zip().read_packed(head.source(), entry, limits)?;
            Ok(Some(match written {
                Some((written, chains)) => against_written(packed, name, written, chains, limits),
                None => Frame::packed(&packed),
            }))
        })
        .collect()
}

pub(super) fn start(
    history: &mut History,
    head: &Reader<File>,
    written: Option<&Written>,
    names: Vec<EntryName>,
    limits: &Limits,
    record: impl FnOnce(Vec<Change>) -> Record,
) -> Result<Staged, String> {
    let chains = written
        .map(|_| history.chains())
        .transpose()
        .map_err(|error| error.to_string())?;
    let against = written.zip(chains.as_ref());
    let frames = if names.len() < PARALLEL_FROM || against.is_none() {
        frames_of(head, against, &names, limits).map_err(detail)?
    } else {
        let threads = std::thread::available_parallelism().map_or(1, |count| count.get());
        let per_thread = names.len().div_ceil(threads);
        std::thread::scope(|scope| {
            let workers: Vec<_> = names
                .chunks(per_thread)
                .map(|chunk| scope.spawn(move || frames_of(head, against, chunk, limits)))
                .collect();
            workers.into_iter().try_fold(Vec::new(), |mut all, worker| {
                all.extend(worker.join().expect("a history thread does not panic")?);
                Ok::<_, Error>(all)
            })
        })
        .map_err(detail)?
    };
    let changes = names
        .into_iter()
        .zip(&frames)
        .map(|(entry, frame)| Change {
            entry,
            before: frame.as_ref().map(Frame::key),
        })
        .collect();
    history
        .stage(frames.into_iter().flatten().collect(), record(changes))
        .map_err(|error| error.to_string())
}

impl Cause {
    pub(super) fn record(
        self,
        rows: usize,
        file_before: FileHash,
        file_after: FileHash,
        origin: FileHash,
        changes: Vec<Change>,
        label: Option<&str>,
    ) -> Record {
        Record {
            kind: match self {
                Cause::Save => RecordKind::Save,
                Cause::Restore(to) => RecordKind::Restore { to },
            },
            at: now_ms(),
            rows: rows as u32,
            file_before,
            file_after,
            changes,
            carried: Vec::new(),
            label: label.and_then(point_label),
            origin: Some(origin),
        }
    }
}

fn point_label(text: &str) -> Option<String> {
    let label: String = text.trim().chars().take(MAX_NAME_CHARS).collect();
    (!label.is_empty()).then_some(label)
}

fn not_in_history() -> Error {
    Error::NotEditable("That point is no longer in this book's history.".to_owned())
}

fn text_of(bytes: Vec<u8>, limits: &Limits) -> Result<String, Error> {
    Ok(decode_and_model(bytes, limits)?.text.as_str().to_owned())
}

impl Book {
    fn state_at(&self, state: &mut WriterState, id: PointId) -> Result<(RecordIx, StateAt), Error> {
        let current = self.file_hash(state)?;
        let records = state.history.records()?;
        let view = landed(records, current);
        view.find(id)
            .and_then(|ix| Some((ix, view.state_at(ix)?)))
            .ok_or_else(not_in_history)
    }

    pub fn history(&self) -> Result<Vec<HistoryPoint>, Error> {
        let mut state = self.lock_state();
        let current = self.file_hash(&mut state)?;
        let records = state.history.records()?;
        Ok(landed(records, current)
            .points
            .iter()
            .rev()
            .filter(|(_, record)| record.listed())
            .map(|(_, record)| HistoryPoint {
                id: record.id(),
                at: record.at,
                kind: match &record.kind {
                    RecordKind::Save => PointKind::Save,
                    RecordKind::Restore { to } => PointKind::Restore {
                        to: records.get(to.0 as usize).map(Record::id),
                    },
                    RecordKind::Named { name } => PointKind::Named { name: name.clone() },
                },
                changed: record
                    .changes
                    .iter()
                    .map(|change| change.entry.clone())
                    .collect(),
                label: record.label.clone(),
            })
            .collect())
    }

    pub fn take_snapshot(&self, name: &str) -> Result<PointId, Error> {
        let name: String = name.trim().chars().take(MAX_NAME_CHARS).collect();
        if name.is_empty() {
            return Err(Error::NotEditable("Give the snapshot a name.".to_owned()));
        }
        let mut state = self.lock_state();
        let _lock = self.data.lock()?;
        self.check_unchanged(&mut state)?;
        let current = self.file_hash(&mut state)?;
        let record = Record {
            kind: RecordKind::Named { name },
            at: now_ms(),
            rows: self.read().rows().len() as u32,
            file_before: current,
            file_after: current,
            changes: Vec::new(),
            carried: Vec::new(),
            label: None,
            origin: Some(self.origin_before_history(current)),
        };
        let id = record.id();
        state.history.append(Vec::new(), record)?;
        Ok(id)
    }

    pub fn history_changes(&self, id: PointId) -> Result<PointChanges, Error> {
        let mut state = self.lock_state();
        let (_, at) = self.state_at(&mut state, id)?;
        let head = self.read();
        Ok(PointChanges {
            rows: rows_at(&mut state.history, &head, &at)?,
            complete: at.complete,
        })
    }

    fn origin_before_history(&self, current: FileHash) -> FileHash {
        self.data.original_base(current).unwrap_or(current)
    }

    fn oldest(&self, state: &mut WriterState) -> Result<Option<(RecordIx, StateAt, u64)>, Error> {
        let current = self.file_hash(state)?;
        let records = state.history.records()?;
        let view = landed(records, current);
        let origin = origin_of(records).or_else(|| self.data.original_base(current));
        if !view.reaches_origin(origin, current) {
            return Err(Error::HistoryDamaged);
        }
        Ok(view
            .points
            .first()
            .and_then(|(ix, record)| Some((*ix, view.state_at(*ix)?, record.at))))
    }

    pub fn original_point(&self) -> Result<Option<PointId>, Error> {
        let mut state = self.lock_state();
        let oldest = self.oldest(&mut state)?;
        let records = state.history.records()?;
        Ok(oldest.map(|(ix, _, _)| records[ix.0 as usize].id()))
    }

    pub(super) fn original_status(&self, state: &mut WriterState) -> Result<Option<u64>, Error> {
        Ok(self
            .oldest(state)?
            .filter(|(_, at, _)| at.complete)
            .map(|(_, _, at_ms)| at_ms / 1000))
    }

    pub(super) fn original_rows(&self, state: &mut WriterState) -> Result<Vec<RevertRow>, Error> {
        let head = self.read();
        match self.oldest(state)? {
            Some((_, at, _)) => rows_at(&mut state.history, &head, &at),
            None => Ok(Vec::new()),
        }
    }

    pub(super) fn revert_from_history(&self, target: RevertTarget) -> Result<CommitReport, Error> {
        let mut state = self.lock_state();
        let _lock = self.data.lock()?;
        let head = self.read();
        self.check_unchanged(&mut state)?;
        let Some((ix, at, _)) = self.oldest(&mut state)? else {
            return Ok(CommitReport::nothing_to_do());
        };
        let whole = matches!(target, RevertTarget::WholeBook);
        let report = self.restore_at(&mut state, &head, ix, &at, target)?;
        if whole && let Some(slot) = &state.slot {
            let _ = slot.clear_deleted();
        }
        Ok(report)
    }

    pub fn release_original_copy(&self) -> Result<u64, Error> {
        if self.original != Original::FromHistory {
            return Ok(0);
        }
        let mut state = self.lock_state();
        let _lock = self.data.lock()?;
        let head = self.read();
        self.check_unchanged(&mut state)?;
        let current = self.file_hash(&mut state)?;
        let oldest = match self.oldest(&mut state) {
            Err(Error::HistoryDamaged) => None,
            found => found?,
        };
        let tip = self.tip(&head);
        let mut freed = 0;
        for slot in self.data.with_copy() {
            let Ok(copy) = slot.open_verified() else {
                continue;
            };
            let Ok(copy_zip) = ZipIndex::parse(&copy, &self.limits) else {
                continue;
            };
            let rebuilds = slot.ledger.base == current
                || oldest.as_ref().is_some_and(|(_, at, _)| {
                    rebuilds_copy(&mut state.history, &head, at, &copy_zip, tip.as_ref())
                });
            if rebuilds {
                freed += slot.remove_copy()?;
            }
        }
        Ok(freed)
    }
}

fn entry_damaged(entry: &EntryName) -> Error {
    Error::Book(format!(
        "The saved version of {} is damaged, so nothing was restored.",
        entry.as_str()
    ))
}

fn rebuilt(
    history: &mut History,
    key: &BlobKey,
    lookup: Lookup,
    entry: &EntryName,
) -> Result<Packed, Error> {
    let packed = history
        .blob(key, lookup)
        .map_err(|_| entry_damaged(entry))?;
    packed
        .clone()
        .unpack(entry.as_str())
        .map_err(|_| entry_damaged(entry))?;
    Ok(packed)
}

fn rebuilt_all(
    history: &mut History,
    head: &Reader<File>,
    tip_limits: Option<&Limits>,
    wanted: &[(&EntryName, &BlobKey)],
) -> Result<Vec<Packed>, Error> {
    let versions = history.versions().ok();
    let rebuild = |chunk: &[(&EntryName, &BlobKey)]| -> Result<Vec<Packed>, Error> {
        let tip = tip_limits.map(|limits| Tip::new(head.zip(), head.source(), limits));
        chunk
            .iter()
            .map(|&(entry, key)| {
                let packed = versions
                    .as_ref()
                    .and_then(|versions| versions.blob(key, Lookup::at(tip.as_ref(), entry)))
                    .ok_or_else(|| entry_damaged(entry))?;
                packed
                    .clone()
                    .unpack(entry.as_str())
                    .map_err(|_| entry_damaged(entry))?;
                Ok(packed)
            })
            .collect()
    };
    if wanted.len() < PARALLEL_FROM {
        return rebuild(wanted);
    }
    let threads = std::thread::available_parallelism().map_or(1, |count| count.get());
    let rebuild = &rebuild;
    std::thread::scope(|scope| {
        let workers: Vec<_> = wanted
            .chunks(wanted.len().div_ceil(threads))
            .map(|chunk| scope.spawn(move || rebuild(chunk)))
            .collect();
        workers.into_iter().try_fold(Vec::new(), |mut all, worker| {
            all.extend(worker.join().expect("a history thread does not panic")?);
            Ok(all)
        })
    })
}

fn rebuilds_copy(
    history: &mut History,
    head: &Reader<File>,
    at: &StateAt,
    copy: &ZipIndex,
    tip: Option<&Tip>,
) -> bool {
    if !at.complete {
        return false;
    }
    let names: BTreeSet<EntryName> = copy
        .entries()
        .iter()
        .chain(head.zip().entries())
        .map(|entry| entry.name.clone())
        .chain(at.known.keys().cloned())
        .collect();
    names.iter().all(|name| {
        let expected = copy.entry(name).map(|entry| (entry.crc32, entry.inflated));
        let got = match at.version(name) {
            Version::Now => head
                .zip()
                .entry(name)
                .map(|entry| (entry.crc32, entry.inflated)),
            Version::Then(None) => None,
            Version::Then(Some(key)) => match rebuilt(history, &key, Lookup::at(tip, name), name) {
                Ok(packed) => Some((packed.crc32, packed.inflated)),
                Err(_) => return false,
            },
            Version::Unknown => return false,
        };
        got == expected
    })
}

fn rows_at(
    history: &mut History,
    head: &Reader<File>,
    at: &StateAt,
) -> Result<Vec<RevertRow>, Error> {
    let mut rows = Vec::new();
    for (entry, before) in &at.known {
        let now = head.zip().entry(entry);
        let kind = match (before, now) {
            (None, Some(_)) => RevertKind::Added,
            (Some(_), None) => RevertKind::Removed,
            (Some(key), Some(_)) => {
                let meta = history.blob_meta(key).ok_or_else(damaged)?;
                if same_as(now, meta.crc32, meta.inflated) {
                    continue;
                }
                RevertKind::Changed
            }
            (None, None) => continue,
        };
        rows.push(RevertRow {
            entry: entry.clone(),
            kind,
        });
    }
    rows.sort_by(|a, b| a.entry.cmp(&b.entry));
    Ok(rows)
}

impl Book {
    pub fn history_diff(&self, id: PointId, entry: &EntryName) -> Result<Vec<DiffPart>, Error> {
        let mut state = self.lock_state();
        let (_, at) = self.state_at(&mut state, id)?;
        let head = self.read();
        let now = match head.zip().entry(entry) {
            Some(found) => text_of(
                head.zip().read_entry(head.source(), found, &self.limits)?,
                &self.limits,
            )?,
            None => String::new(),
        };
        let tip = self.tip(&head);
        let then = match at.version(entry) {
            Version::Now => now.clone(),
            Version::Then(None) => String::new(),
            Version::Then(Some(key)) => text_of(
                state
                    .history
                    .blob(&key, Lookup::at(tip.as_ref(), entry))?
                    .unpack(entry.as_str())?,
                &self.limits,
            )?,
            Version::Unknown => return Err(gap_refusal()),
        };
        Ok(diff_text(&then, &now))
    }

    pub fn restore_point(&self, id: PointId, target: RevertTarget) -> Result<CommitReport, Error> {
        let mut state = self.lock_state();
        let _lock = self.data.lock()?;
        let head = self.read();
        self.check_unchanged(&mut state)?;
        let (ix, at) = self.state_at(&mut state, id)?;
        self.restore_at(&mut state, &head, ix, &at, target)
    }

    fn restore_at(
        &self,
        state: &mut WriterState,
        head: &Reader<File>,
        ix: RecordIx,
        at: &StateAt,
        target: RevertTarget,
    ) -> Result<CommitReport, Error> {
        let tip = self.tip(head);
        let mut changes = match target {
            RevertTarget::WholeBook => {
                if !at.complete {
                    return Err(Error::NotEditable(
                        "Some saves after this point were not recorded, so the whole book cannot be put back exactly. Single chapters can still be restored."
                            .to_owned(),
                    ));
                }
                let mut targets = HashMap::new();
                let mut wanted = Vec::new();
                for (entry, before) in &at.known {
                    match before {
                        None if head.zip().entry(entry).is_some() => {
                            targets.insert(entry.clone(), None);
                        }
                        None => {}
                        Some(key) => wanted.push((entry, key)),
                    }
                }
                let limits = tip.is_some().then_some(&self.limits);
                let packed = rebuilt_all(&mut state.history, head, limits, &wanted)?;
                for ((entry, _), packed) in wanted.into_iter().zip(packed) {
                    if !same_as(head.zip().entry(entry), packed.crc32, packed.inflated) {
                        targets.insert(
                            entry.clone(),
                            Some(NewEntry::from_packed(entry.clone(), packed)),
                        );
                    }
                }
                Restoring {
                    targets,
                    spine_delta: i64::from(at.rows) - head.rows().len() as i64,
                }
            }
            RevertTarget::Chapter(name) => {
                let is_package = name == *head.opf_entry()
                    || head.nav_name() == Some(&name)
                    || head.ncx_name() == Some(&name);
                if is_package {
                    return Err(Error::NotEditable(
                        "The contents change with the book, so only the whole book can be restored."
                            .to_owned(),
                    ));
                }
                let key = match at.version(&name) {
                    Version::Now => None,
                    Version::Then(Some(key)) => Some(key),
                    Version::Then(None) => {
                        return Err(Error::NotEditable(
                            "This chapter did not exist at that point, so only the whole book can be restored."
                                .to_owned(),
                        ));
                    }
                    Version::Unknown => return Err(gap_refusal()),
                };
                let Some(now) = head.zip().entry(&name) else {
                    return Err(match key {
                        Some(_) => Error::NotEditable(
                            "This chapter was removed since that point, so only the whole book can be restored."
                                .to_owned(),
                        ),
                        None => no_chapter_file(),
                    });
                };
                let Some(key) = key else {
                    return Ok(CommitReport::nothing_to_do());
                };
                let packed = rebuilt(
                    &mut state.history,
                    &key,
                    Lookup::at(tip.as_ref(), &name),
                    &name,
                )?;
                if same_as(Some(now), packed.crc32, packed.inflated) {
                    return Ok(CommitReport::nothing_to_do());
                }
                let entry = self.unwrapped(head, at, &name, packed)?;
                Restoring {
                    targets: HashMap::from([(name, Some(entry))]),
                    spine_delta: 0,
                }
            }
        };
        if changes.targets.is_empty() {
            return Ok(CommitReport::nothing_to_do());
        }
        self.commit(
            state,
            head,
            Payload::Rewrite(&mut changes),
            None,
            Cause::Restore(ix),
        )
    }

    pub fn prune_history(&self, cutoff_ms: u64, dry_run: bool) -> Result<Pruned, Error> {
        let mut state = self.lock_state();
        let _lock = self.data.lock()?;
        let current = self.file_hash(&mut state)?;
        let head = self.read();
        let tip = self.tip(&head);
        state
            .history
            .prune(current, cutoff_ms, dry_run, tip.as_ref(), self.original)
    }

    fn tip<'h>(&'h self, head: &'h Reader<File>) -> Option<Tip<'h>> {
        (self.original == Original::FromHistory)
            .then(|| Tip::new(head.zip(), head.source(), &self.limits))
    }

    pub fn replace_with(&self, incoming: &Path) -> Result<(), Error> {
        let mut state = self.lock_state();
        let _lock = self.data.lock()?;
        let current = self.file_hash(&mut state)?;
        let stamp = state.stamp;
        let file = File::open(incoming)?;
        file.sync_all()?;
        let incoming_hash = hash_of(&file)?;
        let reader = Reader::open(file, self.limits)?;
        state.slot = None;
        let mut slot = match self.original {
            Original::FromHistory => Some(self.data.ensure(&self.path, current, self.original)?),
            Original::Copy => self.data.find_valid(current, self.original),
        };
        if incoming_hash != current {
            self.keep_outgoing(&mut state, &reader, current, incoming_hash)?;
        }
        if let Some(slot) = &mut slot {
            slot.set_pending(incoming_hash).map_err(not_placed)?;
        }
        let placed = hit(Step::OutgoingKept).map_err(not_placed).and_then(|()| {
            let unchanged = File::open(&self.path)
                .and_then(|file| hash_of(&file))
                .is_ok_and(|on_disk| on_disk == current)
                && fs::metadata(&self.path).is_ok_and(|meta| FileStamp::of(&meta) == stamp);
            if !unchanged {
                return Err(Error::ChangedOnDisk);
            }
            fs::rename(incoming, &self.path).map_err(not_placed)
        });
        if let Err(error) = placed {
            if let Some(slot) = &mut slot {
                let _ = slot.clear_pending();
            }
            return Err(error);
        }
        let dir_synced = sync_dir(self.path.parent().unwrap_or(Path::new(".")));
        if let (Ok(()), Some(slot)) = (dir_synced, &mut slot) {
            let _ = slot.settle(incoming_hash);
        }
        state.stamp = FileStamp::of(&fs::metadata(&self.path)?);
        state.hash = incoming_hash;
        *self
            .head
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Arc::new(reader);
        Ok(())
    }

    fn keep_outgoing(
        &self,
        state: &mut WriterState,
        incoming: &Reader<File>,
        current: FileHash,
        incoming_hash: FileHash,
    ) -> Result<(), Error> {
        let records = state.history.records()?;
        if records
            .last()
            .is_some_and(|last| last.file_before == current && last.file_after == incoming_hash)
        {
            return Ok(());
        }
        let head = self.read();
        let names = diffed_names(&head, incoming);
        let written = Written {
            zip: incoming.zip(),
            source: incoming.source(),
        };
        let written = (self.original == Original::FromHistory).then_some(&written);
        let rows = head.rows().len();
        let origin = self.origin_before_history(current);
        let staged = start(
            &mut state.history,
            &head,
            written,
            names,
            &self.limits,
            |changes| Cause::Save.record(rows, current, incoming_hash, origin, changes, None),
        )
        .map_err(kept_failed)?;
        state
            .history
            .finish_aside(&staged)
            .map_err(|error| kept_failed(crate::plain_io(&error).to_owned()))
    }

    pub fn delete_backups(&self) -> Result<u64, Error> {
        let mut state = self.lock_state();
        let _lock = self.data.lock()?;
        state.slot = None;
        remove_backups(&self.data)
    }

    fn unwrapped(
        &self,
        head: &Reader<File>,
        at: &StateAt,
        name: &EntryName,
        packed: Packed,
    ) -> Result<NewEntry, Error> {
        let gone: BTreeSet<EntryName> = at
            .known
            .iter()
            .filter(|(entry, before)| before.is_some() && head.zip().entry(entry).is_none())
            .map(|(entry, _)| entry.clone())
            .collect();
        if gone.is_empty() {
            return Ok(NewEntry::from_packed(name.clone(), packed));
        }
        let bytes = packed.clone().unpack(name.as_str())?;
        Ok(match unwrap_links(&bytes, name, &gone, &self.limits)? {
            Some(unwrapped) => NewEntry::deflate(name.clone(), &unwrapped.bytes),
            None => NewEntry::from_packed(name.clone(), packed),
        })
    }
}

fn gap_refusal() -> Error {
    Error::NotEditable(
        "Some saves after this point were not recorded, so this chapter's version from then is not known."
            .to_owned(),
    )
}
