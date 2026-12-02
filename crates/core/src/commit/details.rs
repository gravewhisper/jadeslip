use super::history::Cause;
use super::{Book, CommitReport, Payload};
use crate::Error;
use crate::manage::{
    BookDetails, CoverChange, CoverFacts, PackageChanges, check_after, cover_facts, encode_text,
    sweep,
};
use crate::zip::{EntryName, NewEntry};
use std::collections::{BTreeSet, HashMap};

impl Book {
    pub fn edit_details(&self, details: &BookDetails) -> Result<CommitReport, Error> {
        let mut state = self.lock_state();
        let _lock = self.data.lock()?;
        let head = self.read();
        self.check_unchanged(&mut state)?;
        let names = head.entry_names();
        let docs: Vec<_> = head.toc_docs()?.into_iter().flatten().collect();
        let package = head.package(&docs, &names, Vec::new());
        package.ensure_editable()?;
        let current = head.summary().cover.clone();
        let facts = match details.cover {
            CoverChange::Remove => cover_facts(&head, &package, current.as_ref(), &self.limits)?,
            CoverChange::Keep | CoverChange::Set(_) => CoverFacts::default(),
        };
        let plan = package.plan_details(details, current.as_ref(), &facts)?;
        let mut after: BTreeSet<EntryName> = names.clone();
        for name in &plan.drops {
            after.remove(name);
        }
        for (name, _) in &plan.added {
            after.insert(name.clone());
        }
        check_after(&head, &package, &plan.opf, &plan.docs, &after, &self.limits)?;
        let mut warnings = Vec::new();
        let mut writes = HashMap::new();
        if let Some(page) = &plan.page {
            let gone = BTreeSet::from([page.clone()]);
            let documents = package.documents_except(&gone);
            let (rewritten, found) = sweep(&head, &documents, &gone, &self.limits).all_warnings();
            warnings = found;
            for chapter in rewritten {
                writes.insert(
                    chapter.name.clone(),
                    NewEntry::deflate(chapter.name, &chapter.bytes),
                );
            }
        }
        let mut write = |name: &EntryName, new: &[u8], old: Vec<u8>| {
            if new != old.as_slice() {
                writes.insert(name.clone(), NewEntry::deflate(name.clone(), new));
            }
        };
        write(
            package.opf_name,
            &plan.opf,
            encode_text(package.opf.text_form, package.opf.source.clone()),
        );
        for (doc, bytes) in package.docs.iter().zip(&plan.docs) {
            write(
                doc.name,
                bytes,
                encode_text(doc.toc.text_form, doc.toc.source.clone()),
            );
        }
        for (name, bytes) in &plan.writes {
            writes.insert(name.clone(), NewEntry::deflate(name.clone(), bytes));
        }
        if writes.is_empty() && plan.added.is_empty() && plan.drops.is_empty() {
            return Ok(CommitReport::nothing_to_do());
        }
        let mut changes = PackageChanges {
            writes,
            drops: plan.drops.iter().cloned().collect(),
            added: plan
                .added
                .iter()
                .map(|(name, bytes)| NewEntry::deflate(name.clone(), bytes))
                .collect(),
            delta: plan.delta,
        };
        let mut report = self.commit(
            &mut state,
            &head,
            Payload::Rewrite(&mut changes),
            None,
            Cause::Save,
        )?;
        report.warnings.append(&mut warnings);
        Ok(report)
    }
}
