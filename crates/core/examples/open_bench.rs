use jadeslip_core::{Book, BookKey, Limits, ReadAt, Reader};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

struct Counting {
    file: File,
    bytes: Arc<AtomicU64>,
    reads: Arc<AtomicU64>,
}

impl ReadAt for Counting {
    fn read_exact_at(&self, buf: &mut [u8], offset: u64) -> std::io::Result<()> {
        self.bytes.fetch_add(buf.len() as u64, Ordering::Relaxed);
        self.reads.fetch_add(1, Ordering::Relaxed);
        self.file.read_exact_at(buf, offset)
    }

    fn len(&self) -> std::io::Result<u64> {
        self.file.len()
    }
}

fn drop_cache(path: &Path) {
    let file = File::open(path).expect("open for fadvise");
    let rc = unsafe { libc::posix_fadvise(file.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED) };
    assert_eq!(rc, 0, "posix_fadvise failed");
}

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1e3
}

fn hash_whole(path: &Path) -> f64 {
    let file = File::open(path).expect("open");
    let len = file.metadata().expect("meta").len();
    let start = Instant::now();
    let mut hasher = Sha256::new();
    let mut buf = vec![0; 1 << 20];
    let mut at = 0;
    while at < len {
        let take = (1u64 << 20).min(len - at) as usize;
        std::os::unix::fs::FileExt::read_exact_at(&file, &mut buf[..take], at).expect("read");
        hasher.update(&buf[..take]);
        at += take as u64;
    }
    std::hint::black_box(hasher.finalize());
    ms(start)
}

fn read_whole(path: &Path) -> f64 {
    let file = File::open(path).expect("open");
    let len = file.metadata().expect("meta").len();
    let start = Instant::now();
    let mut buf = vec![0; 1 << 20];
    let mut at = 0;
    while at < len {
        let take = (1u64 << 20).min(len - at) as usize;
        std::os::unix::fs::FileExt::read_exact_at(&file, &mut buf[..take], at).expect("read");
        at += take as u64;
    }
    ms(start)
}

fn reader_steps(path: &Path) -> String {
    let bytes = Arc::new(AtomicU64::new(0));
    let reads = Arc::new(AtomicU64::new(0));
    let source = Counting {
        file: File::open(path).expect("open"),
        bytes: bytes.clone(),
        reads: reads.clone(),
    };
    let start = Instant::now();
    let reader = Reader::open(source, Limits::default()).expect("reader");
    let open = ms(start);
    let after_open = bytes.load(Ordering::Relaxed);
    let start = Instant::now();
    let entries = reader.toc().map(|toc| toc.entries.len()).unwrap_or(0);
    let toc = ms(start);
    let start = Instant::now();
    let first = reader.start_chapter().expect("start");
    let rendered = reader.render(first).expect("render");
    let render = ms(start);
    format!(
        "reader_open {open:.1} ms ({after_open} B in {} reads) toc {toc:.1} ms ({entries} entries) render {render:.1} ms ({} B xhtml) total_read {} B",
        reads.load(Ordering::Relaxed),
        rendered.xhtml.len(),
        bytes.load(Ordering::Relaxed),
    )
}

fn app_open(path: &Path, data: &Path) -> String {
    let start = Instant::now();
    let book = Book::open(path, data, BookKey(0), Limits::default()).expect("book");
    let reader = book.read();
    let entries = reader.toc().map(|toc| toc.entries.len()).unwrap_or(0);
    let first = reader.start_chapter().expect("start");
    let rendered = reader.render(first).expect("render");
    format!(
        "app_open {:.1} ms ({entries} toc entries, {} B xhtml)",
        ms(start),
        rendered.xhtml.len()
    )
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mode = args.next().expect("mode");
    let path = std::path::PathBuf::from(args.next().expect("book"));
    let data = std::path::PathBuf::from(args.next().expect("data dir"));
    let cold = std::env::var_os("COLD").is_some();
    if cold {
        drop_cache(&path);
    }
    let line = match mode.as_str() {
        "hash" => format!("hash {:.1} ms", hash_whole(&path)),
        "read" => format!("read {:.1} ms", read_whole(&path)),
        "reader" => reader_steps(&path),
        "app" => app_open(&path, &data),
        other => panic!("unknown mode {other}"),
    };
    println!("{} {line}", if cold { "cold" } else { "warm" });
}
