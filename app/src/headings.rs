use crate::runs::{Previous, Runs};
use jadeslip_core::Reader;
use serde::Serialize;
use std::sync::Arc;
use std::time::Duration;

const LONG_POLL: Duration = Duration::from_millis(250);
const MAX_BATCH: usize = 400;
const MAX_TITLE_CHARS: usize = 300;

#[derive(Serialize)]
pub struct HeadingBatch {
    titles: Vec<(u32, String)>,
    done: bool,
}

#[derive(Default)]
pub struct Inbox {
    titles: Vec<(u32, String)>,
    done: bool,
}

pub type Headings = Runs<Inbox>;

impl Headings {
    pub fn start(&self, reader: Arc<Reader>, id: u64) {
        self.begin(id, Previous::Cancel, move |run| {
            reader.heading_titles(&run.cancel, &mut |ix, title| {
                run.update(|inbox| {
                    inbox
                        .titles
                        .push((ix.0, title.chars().take(MAX_TITLE_CHARS).collect()))
                });
            });
            run.update(|inbox| inbox.done = true);
        });
    }

    pub fn next(&self, id: u64) -> HeadingBatch {
        let Some(run) = self.get(id) else {
            return HeadingBatch {
                titles: Vec::new(),
                done: true,
            };
        };
        let mut inbox = run.wait(run.inbox(), LONG_POLL, |inbox| {
            !inbox.titles.is_empty() || inbox.done
        });
        let count = inbox.titles.len().min(MAX_BATCH);
        let titles: Vec<_> = inbox.titles.drain(..count).collect();
        HeadingBatch {
            titles,
            done: inbox.done && inbox.titles.is_empty(),
        }
    }
}
