use jadeslip_core::CancelToken;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub struct Run<T> {
    id: u64,
    pub cancel: CancelToken,
    inbox: Mutex<T>,
    arrived: Condvar,
}

impl<T> Run<T> {
    pub fn inbox(&self) -> MutexGuard<'_, T> {
        self.inbox
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn update(&self, change: impl FnOnce(&mut T)) {
        change(&mut self.inbox());
        self.arrived.notify_all();
    }

    pub fn wait<'a>(
        &'a self,
        mut inbox: MutexGuard<'a, T>,
        poll: Duration,
        ready: impl Fn(&T) -> bool,
    ) -> MutexGuard<'a, T> {
        let until = Instant::now() + poll;
        while !ready(&inbox) {
            let now = Instant::now();
            if now >= until {
                break;
            }
            inbox = self
                .arrived
                .wait_timeout(inbox, until - now)
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .0;
        }
        inbox
    }
}

pub enum Previous {
    Cancel,
    YieldToNewer,
    LeaveRunning,
}

#[derive(Default)]
pub struct Runs<T> {
    current: Mutex<Option<Arc<Run<T>>>>,
}

impl<T: Default + Send + 'static> Runs<T> {
    fn current(&self) -> MutexGuard<'_, Option<Arc<Run<T>>>> {
        self.current
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn begin(&self, id: u64, previous: Previous, work: impl FnOnce(&Run<T>) + Send + 'static) {
        let run = Arc::new(Run {
            id,
            cancel: CancelToken::default(),
            inbox: Mutex::new(T::default()),
            arrived: Condvar::new(),
        });
        {
            let mut current = self.current();
            if matches!(previous, Previous::YieldToNewer)
                && current.as_ref().is_some_and(|running| running.id > id)
            {
                return;
            }
            if let Some(old) = current.replace(run.clone())
                && !matches!(previous, Previous::LeaveRunning)
            {
                old.cancel.cancel();
            }
        }
        std::thread::spawn(move || work(&run));
    }

    pub fn cancel(&self, id: u64) {
        if let Some(run) = self.current().as_ref().filter(|run| run.id == id) {
            run.cancel.cancel();
        }
    }

    pub fn get(&self, id: u64) -> Option<Arc<Run<T>>> {
        self.current().as_ref().filter(|run| run.id == id).cloned()
    }
}
