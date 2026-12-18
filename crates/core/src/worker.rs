use crate::replace::Replacer;
use crate::search::{
    Case, Hit, Outcome, POLL, Run, SearchEnd, chapter_thread, counted_hit, hit_at,
};
use crate::{ChapterIx, Limits, Reader};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
#[cfg(unix)]
use std::os::fd::{AsRawFd, FromRawFd};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

#[cfg(unix)]
const BOOK_FD: i32 = 3;
#[cfg(unix)]
const WORKER_NICE: i32 = 10;
const COMPILE_DEADLINE: Duration = Duration::from_secs(5);
const LOAD_DEADLINE: Duration = Duration::from_secs(15);
const MAX_FRAME_BYTES: u64 = 8 << 20;
const FLUSH_HITS: usize = 256;
const FLUSH_AFTER: Duration = Duration::from_millis(20);
const MAX_REPLACED_BYTES: usize = 1 << 20;
pub(crate) const START_FAILED: &str = "Regex search could not start, so nothing was searched.";
const IN_PROCESS_BACKTRACK_LIMIT: usize = 1_000_000;

pub trait PatternEngine {
    type Compiled;
    fn compile(
        pattern: &str,
        case: Case,
        backtrack_limit: Option<usize>,
    ) -> Result<Self::Compiled, String>;
    fn check_template(compiled: &Self::Compiled, template: &str) -> Result<(), String>;
    fn matches(
        compiled: &Self::Compiled,
        text: &str,
        template: Option<&str>,
        emit: &mut dyn FnMut(usize, usize, Option<String>) -> bool,
    ) -> Result<(), String>;
}

#[derive(Serialize, Deserialize)]
enum Request {
    Compile {
        pattern: String,
        case: Case,
        limits: Limits,
        book: u64,
    },
    Chapter(ChapterJob),
    Probe {
        bytes: u64,
    },
}

#[derive(Serialize, Deserialize)]
enum Reply {
    Ready,
    BadPattern(String),
    BadTemplate(String),
    Loaded,
    Hits(Vec<Hit>),
    Done,
    Limited,
    Unreadable(String),
    Probed { refused: bool },
}

fn send<T: Serialize>(out: &mut impl Write, message: &T) -> io::Result<()> {
    serde_json::to_writer(&mut *out, message)?;
    out.write_all(b"\n")?;
    out.flush()
}

fn read_frame<T: for<'de> Deserialize<'de>>(input: &mut impl BufRead) -> Option<T> {
    let mut line = Vec::new();
    let read = input
        .by_ref()
        .take(MAX_FRAME_BYTES)
        .read_until(b'\n', &mut line)
        .ok()?;
    if read == 0 || line.last() != Some(&b'\n') {
        return None;
    }
    serde_json::from_slice(&line).ok()
}

fn exit_on_parent_close() -> Receiver<Request> {
    let (requests, incoming) = mpsc::channel();
    std::thread::spawn(move || {
        let mut input = BufReader::new(io::stdin());
        while let Some(request) = read_frame(&mut input) {
            if requests.send(request).is_err() {
                break;
            }
        }
        unsafe { libc::_exit(0) };
    });
    incoming
}

type ReplySink<'a> = dyn FnMut(Reply) -> io::Result<()> + 'a;

struct ChapterFrames<'a, 'b> {
    out: &'a mut ReplySink<'b>,
    pending: Vec<Hit>,
    flushed_at: Instant,
    found: u32,
    max_hits: u32,
    row_limit: u32,
    oversized: bool,
}

impl ChapterFrames<'_, '_> {
    fn flush(&mut self) -> io::Result<()> {
        self.flushed_at = Instant::now();
        if self.pending.is_empty() {
            return Ok(());
        }
        (self.out)(Reply::Hits(std::mem::take(&mut self.pending)))
    }

    fn wants_row(&self) -> bool {
        self.found < self.row_limit
    }

    fn push(&mut self, hit: Hit) -> bool {
        if hit.replaced.as_ref().map_or(0, String::len) > MAX_REPLACED_BYTES {
            self.oversized = true;
            return false;
        }
        self.pending.push(hit);
        self.found += 1;
        if (self.pending.len() >= FLUSH_HITS || self.flushed_at.elapsed() >= FLUSH_AFTER)
            && self.flush().is_err()
        {
            return false;
        }
        self.found < self.max_hits
    }
}

#[derive(Serialize, Deserialize)]
struct ChapterJob {
    ix: u32,
    max_hits: u32,
    delay_ms: u64,
    template: Option<String>,
    row_limit: u32,
}

fn run_chapter<E: PatternEngine>(
    reader: &Reader<File>,
    compiled: &E::Compiled,
    job: &ChapterJob,
    out: &mut ReplySink,
) -> io::Result<()> {
    let template = job.template.as_deref();
    if let Some(Err(message)) = template.map(|template| E::check_template(compiled, template)) {
        return out(Reply::BadTemplate(message));
    }
    let visible = match reader.visible_text(ChapterIx(job.ix)) {
        Ok(visible) => visible,
        Err(error) => return out(Reply::Unreadable(error.user_message())),
    };
    out(Reply::Loaded)?;
    if job.delay_ms > 0 {
        std::thread::sleep(Duration::from_millis(job.delay_ms));
    }
    let mut frames = ChapterFrames {
        out: &mut *out,
        pending: Vec::new(),
        flushed_at: Instant::now(),
        found: 0,
        max_hits: job.max_hits,
        row_limit: job.row_limit,
        oversized: false,
    };
    let text = visible.as_str();
    let finished = if text.is_empty() {
        Ok(())
    } else {
        E::matches(compiled, text, template, &mut |start, end, replaced| {
            let mut hit = if frames.wants_row() {
                hit_at(&visible, start, end)
            } else {
                counted_hit(&visible, start, end)
            };
            hit.same = replaced.as_deref() == Some(&text[start..end]);
            hit.replaced = replaced;
            frames.push(hit)
        })
    };
    let oversized = frames.oversized;
    frames.flush()?;
    out(match finished {
        Ok(()) if !oversized => Reply::Done,
        _ => Reply::Limited,
    })
}

#[cfg(target_os = "macos")]
fn exit_on_parent_exit() {
    let parent = unsafe { libc::getppid() };
    let queue = unsafe { libc::kqueue() };
    let mut watch: libc::kevent = unsafe { std::mem::zeroed() };
    watch.ident = parent as usize;
    watch.filter = libc::EVFILT_PROC;
    watch.flags = libc::EV_ADD;
    watch.fflags = libc::NOTE_EXIT;
    let watching = parent != 1
        && queue != -1
        && unsafe { libc::kevent(queue, &watch, 1, std::ptr::null_mut(), 0, std::ptr::null()) }
            == 0
        && unsafe { libc::getppid() } == parent;
    if !watching {
        unsafe { libc::_exit(0) };
    }
    std::thread::spawn(move || {
        let mut fired: libc::kevent = unsafe { std::mem::zeroed() };
        while unsafe { libc::kevent(queue, std::ptr::null(), 0, &mut fired, 1, std::ptr::null()) }
            == -1
            && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted
        {}
        unsafe { libc::_exit(0) };
    });
}

fn worker_main<E: PatternEngine>() -> Option<()> {
    #[cfg(target_os = "macos")]
    exit_on_parent_exit();
    let requests = exit_on_parent_close();
    let mut out = BufWriter::new(io::stdout());
    let mut compiled = None;
    let mut reader = None;
    while let Ok(request) = requests.recv() {
        match request {
            Request::Compile {
                pattern,
                case,
                limits,
                book,
            } => match E::compile(&pattern, case, None) {
                Ok(ready) => {
                    let file = unsafe { adopt_book(book) };
                    reader = Some(Reader::open(file, limits).ok()?);
                    compiled = Some(ready);
                    send(&mut out, &Reply::Ready).ok()?;
                }
                Err(message) => send(&mut out, &Reply::BadPattern(message)).ok()?,
            },
            Request::Chapter(job) => {
                run_chapter::<E>(reader.as_ref()?, compiled.as_ref()?, &job, &mut |reply| {
                    send(&mut out, &reply)
                })
                .ok()?;
            }
            Request::Probe { bytes } => {
                let refused = Vec::<u8>::new().try_reserve_exact(bytes as usize).is_err();
                send(&mut out, &Reply::Probed { refused }).ok()?;
            }
        }
    }
    Some(())
}

pub fn run_worker<E: PatternEngine>() -> ! {
    let outcome = worker_main::<E>();
    std::process::exit(if outcome.is_some() { 0 } else { 1 })
}

#[cfg(unix)]
unsafe fn adopt_book(book: u64) -> File {
    unsafe { File::from_raw_fd(book as i32) }
}

#[cfg(windows)]
unsafe fn adopt_book(book: u64) -> File {
    use std::os::windows::io::FromRawHandle;
    unsafe { File::from_raw_handle(book as usize as *mut std::ffi::c_void) }
}

struct Worker {
    child: Child,
    stdin: ChildStdin,
    replies: Receiver<Reply>,
    book: u64,
    #[cfg(target_os = "macos")]
    memory_cap: u64,
    #[cfg(windows)]
    _job: Option<job::Job>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(target_os = "macos")]
struct OpenFds(Vec<libc::proc_fdinfo>);

#[cfg(target_os = "macos")]
impl OpenFds {
    fn sized_for_this_process() -> OpenFds {
        let bytes = unsafe {
            libc::proc_pidinfo(
                libc::getpid(),
                libc::PROC_PIDLISTFDS,
                0,
                std::ptr::null_mut(),
                0,
            )
        };
        let listed = usize::try_from(bytes).unwrap_or(0) / size_of::<libc::proc_fdinfo>();
        OpenFds(Vec::with_capacity(listed + 64))
    }

    unsafe fn close_on_exec_above(&mut self, keep: i32) -> io::Result<()> {
        let size = size_of::<libc::proc_fdinfo>();
        let bytes = unsafe {
            libc::proc_pidinfo(
                libc::getpid(),
                libc::PROC_PIDLISTFDS,
                0,
                self.0.as_mut_ptr().cast(),
                (self.0.capacity() * size) as libc::c_int,
            )
        };
        if bytes <= 0 {
            return Err(io::Error::last_os_error());
        }
        let listed = bytes as usize / size;
        if listed == self.0.capacity() {
            for fd in keep + 1..unsafe { libc::getdtablesize() } {
                unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
            }
            return Ok(());
        }
        for ix in 0..listed {
            let fd = unsafe { (*self.0.as_ptr().add(ix)).proc_fd };
            if fd > keep {
                unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
            }
        }
        Ok(())
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
struct OpenFds;

#[cfg(all(unix, not(target_os = "macos")))]
impl OpenFds {
    fn sized_for_this_process() -> OpenFds {
        OpenFds
    }

    unsafe fn close_on_exec_above(&mut self, keep: i32) -> io::Result<()> {
        #[cfg(target_os = "linux")]
        unsafe {
            libc::close_range(
                keep as libc::c_uint + 1,
                libc::c_uint::MAX,
                libc::CLOSE_RANGE_CLOEXEC as libc::c_int,
            )
        };
        Ok(())
    }
}

#[cfg(target_os = "macos")]
fn footprint(pid: u32) -> Option<u64> {
    let mut usage: libc::rusage_info_v2 = unsafe { std::mem::zeroed() };
    let got = unsafe {
        libc::proc_pid_rusage(
            pid as libc::c_int,
            libc::RUSAGE_INFO_V2,
            (&raw mut usage).cast(),
        )
    };
    (got == 0).then_some(usage.ri_phys_footprint)
}

#[cfg(unix)]
fn harden_child(book_fd: i32, parent: libc::pid_t, open_fds: &mut OpenFds) -> io::Result<()> {
    let check = |result: libc::c_int| {
        if result == -1 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    };
    unsafe {
        #[cfg(target_os = "linux")]
        check(libc::prctl(
            libc::PR_SET_PDEATHSIG,
            libc::SIGKILL as libc::c_ulong,
        ))?;
        if libc::getppid() != parent {
            libc::_exit(1);
        }
        if book_fd == BOOK_FD {
            check(libc::fcntl(BOOK_FD, libc::F_SETFD, 0))?;
        } else {
            check(libc::dup2(book_fd, BOOK_FD))?;
        }
        open_fds.close_on_exec_above(BOOK_FD)?;
        let no_core = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        check(libc::setrlimit(libc::RLIMIT_CORE, &no_core))?;
        libc::setpriority(libc::PRIO_PROCESS, 0, WORKER_NICE);
    }
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn cap_address_space(memory_cap: u64) -> io::Result<()> {
    let memory_cap = libc::rlim_t::try_from(memory_cap).unwrap_or(libc::RLIM_INFINITY);
    let memory = libc::rlimit {
        rlim_cur: memory_cap,
        rlim_max: memory_cap,
    };
    if unsafe { libc::setrlimit(libc::RLIMIT_AS, &memory) } == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(windows)]
mod job {
    use std::fs::File;
    use std::io;
    use std::os::windows::io::AsRawHandle;
    use std::process::Child;
    use windows_sys::Win32::Foundation::{CloseHandle, DuplicateHandle, HANDLE};
    use windows_sys::Win32::Storage::FileSystem::FILE_GENERIC_READ;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    pub(super) const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    pub(super) const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;

    pub(super) struct Job(HANDLE);

    unsafe impl Send for Job {}

    impl Drop for Job {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    fn check(ok: i32) -> io::Result<()> {
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    impl Job {
        pub(super) fn confine(child: &Child, memory_cap: u64) -> io::Result<Job> {
            let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = Job(handle);
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
                | JOB_OBJECT_LIMIT_PROCESS_MEMORY
                | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
            limits.ProcessMemoryLimit = usize::try_from(memory_cap).unwrap_or(usize::MAX);
            check(unsafe {
                SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    (&raw const limits).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )
            })?;
            check(unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle()) })?;
            Ok(job)
        }
    }

    pub(super) fn lend_book(book: &File, child: &Child) -> io::Result<u64> {
        let mut lent: HANDLE = std::ptr::null_mut();
        check(unsafe {
            DuplicateHandle(
                GetCurrentProcess(),
                book.as_raw_handle(),
                child.as_raw_handle(),
                &mut lent,
                FILE_GENERIC_READ,
                0,
                0,
            )
        })?;
        Ok(lent as usize as u64)
    }
}

impl Worker {
    #[cfg(unix)]
    fn launch(exe: &Path, reader: &Reader<File>, memory_cap: u64) -> io::Result<Worker> {
        let book_fd = reader.source().as_raw_fd();
        let parent = unsafe { libc::getpid() };
        let mut command = Command::new(exe);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut open_fds = OpenFds::sized_for_this_process();
        unsafe {
            command.pre_exec(move || {
                harden_child(book_fd, parent, &mut open_fds)?;
                #[cfg(not(target_os = "macos"))]
                cap_address_space(memory_cap)?;
                Ok(())
            });
        }
        let worker = Worker::connect(command.spawn()?, BOOK_FD as u64)?;
        #[cfg(target_os = "macos")]
        let worker = worker.capped_at(memory_cap);
        Ok(worker)
    }

    #[cfg(windows)]
    fn launch(exe: &Path, reader: &Reader<File>, memory_cap: u64) -> io::Result<Worker> {
        use std::os::windows::process::CommandExt;
        let mut command = Command::new(exe);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(job::CREATE_NO_WINDOW | job::BELOW_NORMAL_PRIORITY_CLASS);
        let mut child = command.spawn()?;
        let confined = job::Job::confine(&child, memory_cap)
            .and_then(|confined| Ok((confined, job::lend_book(reader.source(), &child)?)));
        let (confined, book) = match confined {
            Ok(done) => done,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        };
        let mut worker = Worker::connect(child, book)?;
        worker._job = Some(confined);
        Ok(worker)
    }

    fn connect(mut child: Child, book: u64) -> io::Result<Worker> {
        let stdin = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let stdout = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let (replies_in, replies) = mpsc::channel();
        std::thread::spawn(move || {
            let mut input = BufReader::new(stdout);
            while let Some(reply) = read_frame(&mut input) {
                if replies_in.send(reply).is_err() {
                    break;
                }
            }
        });
        Ok(Worker {
            child,
            stdin,
            replies,
            book,
            #[cfg(target_os = "macos")]
            memory_cap: u64::MAX,
            #[cfg(windows)]
            _job: None,
        })
    }

    #[cfg(target_os = "macos")]
    fn capped_at(mut self, memory_cap: u64) -> Worker {
        self.memory_cap = memory_cap;
        self
    }

    #[cfg(target_os = "macos")]
    fn over_cap(&self) -> bool {
        footprint(self.child.id()).is_some_and(|used| used > self.memory_cap)
    }

    #[cfg(not(target_os = "macos"))]
    fn over_cap(&self) -> bool {
        false
    }

    fn request(&mut self, request: &Request) -> io::Result<()> {
        send(&mut self.stdin, request)
    }

    fn compile(
        &mut self,
        pattern: &str,
        case: Case,
        limits: Limits,
        stopped: &dyn Fn() -> bool,
    ) -> Result<(), Started> {
        self.request(&Request::Compile {
            pattern: pattern.to_owned(),
            case,
            limits,
            book: self.book,
        })
        .map_err(|_| Started::Died)?;
        let deadline = Instant::now() + COMPILE_DEADLINE;
        while Instant::now() < deadline {
            if stopped() {
                return Err(Started::Stopped);
            }
            if self.over_cap() {
                return Err(Started::Died);
            }
            match self.replies.recv_timeout(POLL) {
                Ok(Reply::Ready) => return Ok(()),
                Ok(Reply::BadPattern(message)) => return Err(Started::Bad(message)),
                Ok(_) | Err(RecvTimeoutError::Disconnected) => return Err(Started::Died),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
        Err(Started::Died)
    }
}

enum Started {
    Bad(String),
    Died,
    NoWorker,
    Stopped,
}

fn delay_of(run: &Run, chapter: ChapterIx) -> u64 {
    run.options
        .delay
        .as_ref()
        .map_or(0, |delay| delay(chapter).as_millis() as u64)
}

fn chapter_job(run: &Run, chapter: ChapterIx, delay_ms: u64) -> ChapterJob {
    let scan = run.scan.as_deref();
    ChapterJob {
        ix: chapter.0,
        max_hits: run.hits_wanted(),
        delay_ms,
        template: scan.and_then(|scan| match &scan.replacer {
            Replacer::Template(template) => Some(template.clone()),
            Replacer::Literal { .. } | Replacer::Found | Replacer::Remove => None,
        }),
        row_limit: scan.map_or(u32::MAX, |scan| scan.row_limit),
    }
}

fn wait_for_chapter(worker: &mut Worker, run: &Run, chapter: ChapterIx) -> (Outcome, bool) {
    let mut hits = Vec::new();
    let sent = worker.request(&Request::Chapter(chapter_job(
        run,
        chapter,
        delay_of(run, chapter),
    )));
    if sent.is_err() {
        return (Outcome::Limited(hits), false);
    }
    let mut deadline = Instant::now() + LOAD_DEADLINE;
    loop {
        if run.is_stopped() {
            return (Outcome::Limited(hits), false);
        }
        let now = Instant::now();
        if now >= deadline || worker.over_cap() {
            return (Outcome::Limited(hits), false);
        }
        match worker.replies.recv_timeout(POLL.min(deadline - now)) {
            Ok(Reply::Loaded) => deadline = Instant::now() + run.deadline_for(chapter),
            Ok(Reply::Hits(more)) => hits.extend(more),
            Ok(Reply::Done) => return (Outcome::Hits(hits), true),
            Ok(Reply::Limited) => return (Outcome::Limited(hits), true),
            Ok(Reply::Unreadable(message)) => return (Outcome::Unreadable(message), true),
            Ok(Reply::BadTemplate(message)) => {
                run.end_early(SearchEnd::BadPattern(message));
                return (Outcome::Limited(hits), true);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Ok(_) | Err(RecvTimeoutError::Disconnected) => {
                return (Outcome::Limited(hits), false);
            }
        }
    }
}

struct Pattern {
    exe: Arc<Path>,
    text: Arc<str>,
    case: Case,
}

fn start_worker(run: &Run, pattern: &Pattern) -> Result<Worker, Started> {
    let mut worker = Worker::launch(&pattern.exe, &run.reader, run.options.memory_cap)
        .map_err(|_| Started::NoWorker)?;
    worker.compile(&pattern.text, pattern.case, run.reader.limits(), &|| {
        run.is_stopped()
    })?;
    Ok(worker)
}

fn supervise(run: &Run, pattern: &Pattern, mut worker: Option<Worker>) {
    while let Some((position, chapter)) = run.take() {
        let Some(permit) = run.permit_for(chapter) else {
            return;
        };
        if worker.is_none() {
            worker = start_worker(run, pattern).ok();
        }
        let Some(running) = worker.as_mut() else {
            run.put(position, Outcome::Limited(Vec::new()));
            continue;
        };
        let (outcome, keep) = wait_for_chapter(running, run, chapter);
        drop(permit);
        if !keep {
            worker = None;
        }
        run.put(position, outcome);
    }
}

pub(crate) fn start_pool(run: &Arc<Run>, exe: &Path, pattern: &str, case: Case) {
    let pattern = Arc::new(Pattern {
        exe: exe.into(),
        text: pattern.into(),
        case,
    });
    let run = run.clone();
    std::thread::spawn(move || {
        let first = match start_worker(&run, &pattern) {
            Ok(first) => first,
            Err(Started::Bad(message)) => return run.end_early(SearchEnd::BadPattern(message)),
            Err(Started::Stopped) => return,
            Err(Started::NoWorker) => {
                return run.end_early(SearchEnd::Failed(START_FAILED.to_owned()));
            }
            Err(Started::Died) => {
                return run.end_early(SearchEnd::BadPattern(
                    "That pattern is too complex to run.".to_owned(),
                ));
            }
        };
        for _ in 1..run.options.threads.max(1) {
            let run = run.clone();
            let pattern = pattern.clone();
            std::thread::spawn(move || supervise(&run, &pattern, None));
        }
        supervise(&run, &pattern, Some(first));
    });
}

#[derive(Clone, Copy)]
pub struct InProcessEngine {
    pub(crate) start: fn(&Arc<Run>, &str, Case),
}

impl InProcessEngine {
    pub fn new<E: PatternEngine + 'static>() -> InProcessEngine
    where
        E::Compiled: Send + Sync + 'static,
    {
        InProcessEngine {
            start: start_in_process::<E>,
        }
    }
}

fn start_in_process<E: PatternEngine + 'static>(run: &Arc<Run>, pattern: &str, case: Case)
where
    E::Compiled: Send + Sync + 'static,
{
    let run = run.clone();
    let pattern = pattern.to_owned();
    std::thread::spawn(move || {
        let compiled = match E::compile(&pattern, case, Some(IN_PROCESS_BACKTRACK_LIMIT)) {
            Ok(compiled) => Arc::new(compiled),
            Err(message) => return run.end_early(SearchEnd::BadPattern(message)),
        };
        for _ in 0..run.options.threads.max(1) {
            let run = run.clone();
            let compiled = compiled.clone();
            std::thread::spawn(move || {
                chapter_thread(&run, |chapter| {
                    search_in_process::<E>(&run, &compiled, chapter)
                });
            });
        }
    });
}

fn search_in_process<E: PatternEngine>(
    run: &Run,
    compiled: &E::Compiled,
    chapter: ChapterIx,
) -> Outcome {
    let mut hits = Vec::new();
    let mut ended = None;
    let mut deadline = Instant::now() + LOAD_DEADLINE;
    let job = chapter_job(run, chapter, 0);
    let sent = run_chapter::<E>(&run.reader, compiled, &job, &mut |reply| {
        if run.is_stopped() || Instant::now() >= deadline {
            return Err(io::ErrorKind::TimedOut.into());
        }
        match reply {
            Reply::Loaded => deadline = Instant::now() + run.deadline_for(chapter),
            Reply::Hits(more) => hits.extend(more),
            reply => ended = Some(reply),
        }
        Ok(())
    });
    if sent.is_err() {
        return Outcome::Limited(hits);
    }
    match ended {
        Some(Reply::Done) => Outcome::Hits(hits),
        Some(Reply::Unreadable(message)) => Outcome::Unreadable(message),
        Some(Reply::BadTemplate(message)) => {
            run.end_early(SearchEnd::BadPattern(message));
            Outcome::Limited(hits)
        }
        _ => Outcome::Limited(hits),
    }
}

#[doc(hidden)]
pub fn probe_worker(
    exe: &Path,
    reader: &Reader<File>,
    memory_cap: u64,
    bytes: u64,
) -> io::Result<(bool, u32)> {
    let mut worker = Worker::launch(exe, reader, memory_cap)?;
    worker.request(&Request::Probe { bytes })?;
    match worker.replies.recv_timeout(Duration::from_secs(5)) {
        Ok(Reply::Probed { refused }) => Ok((refused, worker.child.id())),
        _ => Err(io::ErrorKind::BrokenPipe.into()),
    }
}
