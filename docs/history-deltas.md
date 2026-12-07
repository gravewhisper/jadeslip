# Store each save's old chapters as deltas

Status: built for `Original::FromHistory`. The throwaway prototype that measured the options is in `bench/history-patches/`.

## The problem

A save keeps the previous version of every file it changes, whole, as the compressed body copied from the EPUB. Before the first edit, the book also gets a full copy of the original EPUB in `books/<key>/backups/book.epub`.

On a big web novel, one Clean up that touches every chapter adds about the size of the book to the history log, even when each chapter only lost a title. Together with the original copy, one book-wide edit roughly doubles or triples the space the book takes.

Measured with the prototype on `Emperor_S_Domination_c1-6127.epub` (6,193 chapters, 20.4 MB file, 45.6 MB of chapter text), after four saves: a new title in every chapter, 100 one-letter typo fixes, a character renamed everywhere, and the first paragraph removed from every chapter:

| How old versions are stored | History log | With the original copy |
| --- | --- | --- |
| Whole compressed chapters, as today | 56.4 MB | 76.8 MB |
| Core's text form, against the newer version | 1.6 MB | 1.6 MB, no copy |
| Word-level patches, deflated | 0.56 MB | 0.56 MB, no copy |

`Nine Star Hegemon Body Arts c1-4698.epub` (4,748 chapters, 20.4 MB) gives 59.2 MB today, 1.96 MB in the text form, and 0.74 MB with word patches.

Every patched variant rebuilt each original chapter byte for byte from the final book in the prototype run.

## Core already has the delta format

`history.rs` stores a version in one of two forms:

- `Form::Packed` is a compressed body copied from the ZIP.
- `Form::Text(Some(base))` is the text compressed by `history/text.rs::squeeze` with a 24 KB window of another version as the deflate dictionary. `read_copy` rebuilds it by first rebuilding `base`, up to `MAX_CHAIN` (64) steps. The base can be the newer text that the caller passes in, so the version in the live EPUB can serve as a base without being stored.

Only `history/prune.rs` writes the text form today, when it folds dropped points. Every save writes `Form::Packed`.

This proposal makes saves write the text form for text entries, with the version they replace as the base. That is a reverse delta: the live EPUB holds the newest text in full, and each older version is stored as the difference to the one after it. Git packfiles use the same layout.

## Why the text form and not word patches

Word patches are about three times smaller in the measurements above. The text form still wins:

- It already exists, with its reader, the chain limit, and tests. Word patches would need a new frame kind, a new reader, and a diff dependency.
- It costs less time. For 6,193 chapters, `squeeze` plus a full `expand` check took 0.13 s, against 0.8 s for the word diff alone (one run each, desktop CPU).
- The gap that remains is about 1 MB on a 20 MB book. Removing the original copy and the whole-chapter versions saves about 75 MB.

## Design

### Saves write deltas

For each changed entry whose media type is text (XHTML, HTML, CSS, OPF, NCX), the save stores the old version as `Form::Text(Some(new_key))`, where `new_key` is the `BlobKey` of the version the save writes. Pictures and fonts stay `Form::Packed`.

When a later save changes that chapter again, the version it replaces gets stored with the next newer version as its base. The chain grows by one, and every older version still resolves.

The save stores `Form::Packed` instead when the chain for that entry would pass `MAX_CHAIN`. That keeps the worst-case rebuild at 64 steps, as git's `pack.depth` does.

### The original copy becomes optional

A `LibraryConfig` flag, `keep_original_copy`, decides whether the first edit writes `backups/book.epub`. The desktop keeps it on. The phone turns it off.

With the flag off:

1. **Put back the original** restores the oldest history point for the whole book, instead of reading the backup slot.
2. Pruning never drops the oldest point. Points older than the cutoff fold into it, the way they already fold into the kept point before them. Today, points before the first kept point are dropped.
3. A save whose history write fails is refused. Today it goes through with a warning and leaves a gap.

### Integrity

Each stored body is keyed by its SHA-256, and `BlobMeta` keeps the CRC-32 and length of the rebuilt text. A restore rebuilds every entry and checks both before it writes anything. On a mismatch it refuses and names the entry. A damaged version therefore fails loudly and never produces a half-restored book.

A damaged version breaks the chain for that one entry at that point and older. Other chapters and newer points still restore. A backup file always includes the history log, so it is the second copy that protects against this. Git relies on clones the same way.

### Retention squashes points

Clearing old history merges points. It does not delete the way back. A dropped point's versions fold into the kept point before it, so the kept point stores the difference between itself and the next kept point. With the flag off, the oldest point is always kept, so the original can always be rebuilt. Only the in-between steps go away, as with a git squash.

### Book identity

`BookKey` comes from a hash of the OPF text and the spine length (`Reader::open` in `book.rs`), not from the file bytes. A restored entry is recompressed, so the rebuilt file is not byte-identical to the original EPUB, but its key, text and resources are the same.

## Migration

Old logs need no rewrite, because both forms are already readable. New saves write deltas from the first save after the update.

On the phone, an existing original copy is deleted only after the oldest point rebuilds every entry with the CRC-32 and length that the copy holds. If any entry fails that check, the copy stays.

## Open questions

- Phone timing. `squeeze` over 6,000 chapters takes 0.13 s on a desktop. A phone is likely three to five times slower. This is a guess until it is measured on the emulator.
- Whether `squeeze`'s 8 KB pieces and 24 KB window should grow. They cost about 3x against word patches on chapters with one long line, as in both test books.

## Reproduce

```sh
cargo run --release --manifest-path bench/history-patches/Cargo.toml -- path/to/book.epub
```

The prototype prints counts and sizes only, never book text. It is throwaway. The real change goes in `crates/core/src/history.rs` and `crates/core/src/commit/history.rs`.
