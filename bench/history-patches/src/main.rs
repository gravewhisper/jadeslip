mod squeeze;
use similar::{Algorithm, DiffOp, TextDiff};
use std::io::Read;
use std::time::Instant;

struct Chapter {
    text: Vec<u8>,
    packed: u64,
}

fn load(path: &str) -> (Vec<Chapter>, u64) {
    let file = std::fs::File::open(path).unwrap();
    let size = file.metadata().unwrap().len();
    let mut zip = zip::ZipArchive::new(file).unwrap();
    let mut chapters = Vec::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().to_ascii_lowercase();
        if name.ends_with(".xhtml") || name.ends_with(".html") || name.ends_with(".htm") {
            let packed = entry.compressed_size();
            let mut text = Vec::new();
            entry.read_to_end(&mut text).unwrap();
            chapters.push(Chapter { text, packed });
        }
    }
    (chapters, size)
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from >= hay.len() {
        return None;
    }
    hay[from..]
        .windows(needle.len())
        .position(|w| w.eq_ignore_ascii_case(needle))
        .map(|p| p + from)
}

fn retitle(text: &[u8], i: usize) -> Option<Vec<u8>> {
    for tag in [&b"h1"[..], b"h2", b"h3", b"title"] {
        let open = [b"<", tag].concat();
        let close = [b"</", tag, b">"].concat();
        let Some(start) = find(text, &open, 0) else { continue };
        let Some(gt) = find(text, b">", start) else { continue };
        let Some(end) = find(text, &close, gt) else { continue };
        let mut out = text[..gt + 1].to_vec();
        out.extend_from_slice(format!("Chapter {}", i + 1).as_bytes());
        out.extend_from_slice(&text[end..]);
        return (out != text).then_some(out);
    }
    None
}

fn strip_first_paragraph(text: &[u8]) -> Option<Vec<u8>> {
    let (start, end) = match find(text, b"<p", 0) {
        Some(start) => (start, find(text, b"</p>", start)? + 4),
        None => {
            let body = find(text, b"</h1>", 0).or_else(|| find(text, b"<body", 0))?;
            let first = find(text, b"<br", body)?;
            let after = find(text, b">", first)? + 1;
            let next = find(text, b"<br", after)?;
            (after, find(text, b">", next)? + 1)
        }
    };
    let mut out = text[..start].to_vec();
    out.extend_from_slice(&text[end..]);
    Some(out)
}

fn typo(text: &[u8], seed: u64) -> Option<Vec<u8>> {
    let mut at = (seed as usize) % text.len().max(1);
    while at < text.len() {
        if text[at].is_ascii_lowercase() && at > 0 && text[at - 1].is_ascii_lowercase() {
            let mut out = text.to_vec();
            out[at] = if text[at] == b'e' { b'a' } else { b'e' };
            return Some(out);
        }
        at += 1;
    }
    None
}

fn words_outside_tags(text: &[u8], mut each: impl FnMut(usize, usize)) {
    let mut in_tag = false;
    let mut start = None;
    for (i, &b) in text.iter().enumerate() {
        if b == b'<' {
            in_tag = true;
        }
        let letter = !in_tag && b.is_ascii_alphabetic();
        match (letter, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                each(s, i);
                start = None;
            }
            _ => {}
        }
        if b == b'>' {
            in_tag = false;
        }
    }
}

fn top_name(chapters: &[Vec<u8>]) -> Vec<u8> {
    let mut counts = std::collections::HashMap::<Vec<u8>, usize>::new();
    for text in chapters {
        words_outside_tags(text, |s, e| {
            let w = &text[s..e];
            if w.len() >= 4 && w[0].is_ascii_uppercase() && w[1..].iter().all(u8::is_ascii_lowercase) {
                *counts.entry(w.to_vec()).or_default() += 1;
            }
        });
    }
    let common: [&[u8]; 12] = [b"This", b"That", b"What", b"There", b"They", b"When", b"With", b"However", b"Chapter", b"Then", b"After", b"Even"];
    counts
        .into_iter()
        .filter(|(w, _)| !common.contains(&w.as_slice()))
        .max_by_key(|(_, c)| *c)
        .unwrap()
        .0
}

fn rename(text: &[u8], name: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len());
    let mut last = 0;
    let mut hit = false;
    words_outside_tags(text, |s, e| {
        if &text[s..e] == name {
            out.extend_from_slice(&text[last..s]);
            out.extend_from_slice(name);
            out.extend_from_slice(b"ius");
            last = e;
            hit = true;
        }
    });
    out.extend_from_slice(&text[last..]);
    hit.then_some(out)
}

fn varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

fn read_varint(data: &[u8], at: &mut usize) -> u64 {
    let mut v = 0u64;
    let mut shift = 0;
    loop {
        let b = data[*at];
        *at += 1;
        v |= u64::from(b & 0x7f) << shift;
        if b & 0x80 == 0 {
            return v;
        }
        shift += 7;
    }
}

#[derive(Clone, Copy)]
enum Grain {
    Lines,
    Words,
}

fn reverse_patch(source: &[u8], target: &[u8], grain: Grain) -> Vec<u8> {
    let mut config = TextDiff::configure();
    config.algorithm(Algorithm::Myers);
    let diff = match grain {
        Grain::Lines => config.diff_lines(source, target),
        Grain::Words => config.diff_words(source, target),
    };
    let src_tokens = diff.old_slices();
    let dst_tokens = diff.new_slices();
    let mut src_off = vec![0usize; src_tokens.len() + 1];
    for (i, t) in src_tokens.iter().enumerate() {
        src_off[i + 1] = src_off[i] + t.len();
    }
    let mut out = Vec::new();
    let mut pending_copy: Option<(usize, usize)> = None;
    let mut pending_lit: Vec<u8> = Vec::new();
    let flush_copy = |out: &mut Vec<u8>, c: &mut Option<(usize, usize)>| {
        if let Some((s, l)) = c.take() {
            out.push(0);
            varint(out, s as u64);
            varint(out, l as u64);
        }
    };
    let flush_lit = |out: &mut Vec<u8>, lit: &mut Vec<u8>| {
        if !lit.is_empty() {
            out.push(1);
            varint(out, lit.len() as u64);
            out.extend_from_slice(lit);
            lit.clear();
        }
    };
    for op in diff.ops() {
        match *op {
            DiffOp::Equal { old_index, len, .. } => {
                flush_lit(&mut out, &mut pending_lit);
                let s = src_off[old_index];
                let l = src_off[old_index + len] - s;
                pending_copy = match pending_copy {
                    Some((ps, pl)) if ps + pl == s => Some((ps, pl + l)),
                    other => {
                        flush_copy(&mut out, &mut other.clone());
                        if let Some((ps, pl)) = other {
                            let _ = (ps, pl);
                        }
                        Some((s, l))
                    }
                };
            }
            DiffOp::Delete { .. } => {}
            DiffOp::Insert { new_index, new_len, .. } | DiffOp::Replace { new_index, new_len, .. } => {
                flush_copy(&mut out, &mut pending_copy);
                for t in &dst_tokens[new_index..new_index + new_len] {
                    pending_lit.extend_from_slice(t);
                }
            }
        }
    }
    flush_copy(&mut out, &mut pending_copy);
    flush_lit(&mut out, &mut pending_lit);
    out
}

fn apply(source: &[u8], patch: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < patch.len() {
        let tag = patch[at];
        at += 1;
        if tag == 0 {
            let s = read_varint(patch, &mut at) as usize;
            let l = read_varint(patch, &mut at) as usize;
            out.extend_from_slice(&source[s..s + l]);
        } else {
            let l = read_varint(patch, &mut at) as usize;
            out.extend_from_slice(&patch[at..at + l]);
            at += l;
        }
    }
    out
}

struct Save {
    name: &'static str,
    old: Vec<(usize, Vec<u8>)>,
    seconds_lines: f64,
    seconds_words: f64,
    squeezed: usize,
    seconds_squeeze: f64,
    lines: Vec<(usize, Vec<u8>)>,
    words: Vec<(usize, Vec<u8>)>,
}

fn deflate(data: &[u8], level: u8) -> usize {
    miniz_oxide::deflate::compress_to_vec(data, level).len()
}

fn bundle(patches: &[(usize, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, p) in patches {
        varint(&mut out, *i as u64);
        varint(&mut out, p.len() as u64);
        out.extend_from_slice(p);
    }
    out
}

fn mb(b: usize) -> String {
    format!("{:.2} MB", b as f64 / 1_000_000.0)
}

fn main() {
    let path = std::env::args().nth(1).expect("epub path");
    let (chapters, file_size) = load(&path);
    let original: Vec<Vec<u8>> = chapters.iter().map(|c| c.text.clone()).collect();
    let packed: Vec<u64> = chapters.iter().map(|c| c.packed).collect();
    let text_bytes: usize = original.iter().map(Vec::len).sum();
    println!("chapters {} file {} text {}", original.len(), mb(file_size as usize), mb(text_bytes));

    let name = top_name(&original);
    let mut book = original.clone();
    let mut saves: Vec<Save> = Vec::new();
    let ops: Vec<(&'static str, Box<dyn Fn(usize, &[u8]) -> Option<Vec<u8>>>)> = vec![
        ("retitle every chapter", Box::new(|i, t| retitle(t, i))),
        ("100 typo fixes", Box::new(|i, t| {
            let picked = (i as u64).wrapping_mul(2654435761) % 1000 < (100_000 / original.len().max(1)) as u64;
            if picked { typo(t, (i as u64).wrapping_mul(40503)) } else { None }
        })),
        ("rename top name everywhere", Box::new(|_, t| rename(t, &name))),
        ("strip first paragraph everywhere", Box::new(|_, t| strip_first_paragraph(t))),
    ];
    for (label, op) in &ops {
        let mut old = Vec::new();
        let mut changed = Vec::new();
        for (i, text) in book.iter().enumerate() {
            if let Some(new) = op(i, text) {
                old.push((i, text.clone()));
                changed.push((i, new));
            }
        }
        for (i, new) in changed {
            book[i] = new;
        }
        let t = Instant::now();
        let lines: Vec<_> = old.iter().map(|(i, o)| (*i, reverse_patch(&book[*i], o, Grain::Lines))).collect();
        let seconds_lines = t.elapsed().as_secs_f64();
        let t = Instant::now();
        let words: Vec<_> = old.iter().map(|(i, o)| (*i, reverse_patch(&book[*i], o, Grain::Words))).collect();
        let seconds_words = t.elapsed().as_secs_f64();
        let t = Instant::now();
        let mut squeezed = 0;
        for (i, o) in &old {
            let body = squeeze::squeeze(o, Some(&book[*i])).unwrap();
            assert_eq!(squeeze::expand(&body, Some(&book[*i]), o.len() as u64).unwrap(), *o);
            squeezed += body.len();
        }
        let seconds_squeeze = t.elapsed().as_secs_f64();
        saves.push(Save { name: label, old, seconds_lines, seconds_words, squeezed, seconds_squeeze, lines, words });
    }

    let mut seen_first = vec![false; original.len()];
    let mut totals = [0usize; 6];
    println!("\nsave | chapters | A whole | B zstd bundle | C lines+deflate | C lines+zstd | D words+deflate | D words+zstd | diff s (lines/words)");
    for save in &saves {
        let whole: usize = save
            .old
            .iter()
            .map(|(i, o)| {
                if !seen_first[*i] {
                    seen_first[*i] = true;
                    packed[*i] as usize
                } else {
                    deflate(o, 6)
                }
            })
            .sum();
        let mut cat = Vec::new();
        for (_, o) in &save.old {
            cat.extend_from_slice(o);
        }
        let zb = zstd::bulk::compress(&cat, 19).unwrap().len();
        let lb = bundle(&save.lines);
        let wb = bundle(&save.words);
        let row = [whole, zb, deflate(&lb, 9), zstd::bulk::compress(&lb, 19).unwrap().len(), deflate(&wb, 9), zstd::bulk::compress(&wb, 19).unwrap().len()];
        for (t, r) in totals.iter_mut().zip(row) {
            *t += r;
        }
        println!(
            "{} | {} | {} | {} | {} | {} | {} | {} | {:.2}/{:.2}",
            save.name, save.old.len(), mb(row[0]), mb(row[1]), mb(row[2]), mb(row[3]), mb(row[4]), mb(row[5]), save.seconds_lines, save.seconds_words
        );
    }
    for save in &saves {
        println!("core text form against the newer version | {} | {} | {:.2} s incl. verify", save.name, mb(save.squeezed), save.seconds_squeeze);
    }
    println!("core text form total {}", mb(saves.iter().map(|s| s.squeezed).sum()));
    println!("total | | {} | {} | {} | {} | {} | {}", mb(totals[0]), mb(totals[1]), mb(totals[2]), mb(totals[3]), mb(totals[4]), mb(totals[5]));
    println!("\nstorage beside the current book: today (A + original copy) {} | A without copy {} | best patches {}",
        mb(totals[0] + file_size as usize), mb(totals[0]), mb(*totals[2..].iter().min().unwrap()));

    for (grain, pick) in [("lines", 0), ("words", 1)] {
        let t = Instant::now();
        let mut back = book.clone();
        for save in saves.iter().rev() {
            let patches = if pick == 0 { &save.lines } else { &save.words };
            for (i, p) in patches {
                back[*i] = apply(&back[*i], p);
            }
        }
        let secs = t.elapsed().as_secs_f64();
        let exact = back == original;
        println!("restore original from patches ({grain}): {:.3} s, byte-exact {}", secs, exact);
        assert!(exact);
    }
}
