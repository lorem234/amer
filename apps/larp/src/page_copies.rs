//! The copies of finished transient pages into the heap's card buffer
//! (`larp_gpu::heapfeed`), done beside the title's render thread. That
//! thread enqueues every list of a frame, and the pages an enqueue names
//! were copied there: 20% of its time in a play recording, while the thread
//! that submits the lists waited for the next 80% of its own.
//!
//! An enqueue leaves its pages here before the title posts the lists that
//! read them. Two helpers copy them, and the title's submission
//! ([`before_lists`], first thing in `ExecuteCommandLists`) copies what no
//! helper has begun and waits for what one has, so that no list runs ahead
//! of its bytes. The title gives a page out again only when the card is
//! through with those lists, so its bytes stand until they are copied.
//! Should a copy come later still (a batch without a list), it carries the
//! page's bytes of that moment, and the page's next copy follows it: of two
//! copies of the same bytes the later one read them later
//! (`larp_gpu::heapfeed`, the stripe locks).

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, Once, PoisonError};

use larp_hle::heapfeed::{self, Event};
use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};

use crate::hooks::Spans;

/// Bytes `[at, at + len)` of title memory that are final.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Piece {
    pub at: usize,
    pub len: usize,
    pub event: Event,
}

/// The most one thread copies at a time: a page is shared out.
const MOST: usize = 64 << 10;
/// An enqueue with fewer bytes than this copies them itself: waking a
/// helper takes as long.
const FEW: usize = 24 << 10;
const HELPERS: usize = 2;

struct Waiting {
    pieces: VecDeque<Piece>,
    /// Pieces taken and not copied yet.
    running: usize,
}

struct Copies {
    waiting: Mutex<Waiting>,
    /// Pieces waiting or running, for a submission with none to wait for.
    left: AtomicUsize,
    given: Condvar,
    done: Condvar,
}

static COPIES: Copies = Copies::NEW;

impl Copies {
    const NEW: Self = Copies {
        waiting: Mutex::new(Waiting { pieces: VecDeque::new(), running: 0 }),
        left: AtomicUsize::new(0),
        given: Condvar::new(),
        done: Condvar::new(),
    };

    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn give(&self, pieces: &[Piece]) {
        let mut waiting = self.lock();
        for p in pieces {
            let mut at = p.at;
            while at < p.at + p.len {
                let len = (p.at + p.len - at).min(MOST);
                waiting.pieces.push_back(Piece { at, len, event: p.event });
                self.left.fetch_add(1, Ordering::Relaxed);
                at += len;
            }
        }
        drop(waiting);
        self.given.notify_all();
    }

    /// Copies the first waiting piece with the lock let go, if there is one.
    fn copy_one<'a>(&'a self, mut waiting: MutexGuard<'a, Waiting>, copy: &impl Fn(Piece)) -> (MutexGuard<'a, Waiting>, bool) {
        let Some(piece) = waiting.pieces.pop_front() else { return (waiting, false) };
        waiting.running += 1;
        drop(waiting);
        copy(piece);
        let mut waiting = self.lock();
        waiting.running -= 1;
        self.left.fetch_sub(1, Ordering::Release);
        if waiting.running == 0 && waiting.pieces.is_empty() {
            self.done.notify_all();
        }
        (waiting, true)
    }

    /// Returns once every piece given before the call is copied, those no
    /// thread has begun by this one. Whether there was any.
    fn settle(&self, copy: &impl Fn(Piece)) -> bool {
        if self.left.load(Ordering::Acquire) == 0 {
            return false;
        }
        let mut waiting = self.lock();
        loop {
            let copied;
            (waiting, copied) = self.copy_one(waiting, copy);
            if copied {
                continue;
            }
            if waiting.running == 0 {
                return true;
            }
            waiting = self.done.wait(waiting).unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn help(&self, copy: &impl Fn(Piece)) -> ! {
        let mut waiting = self.lock();
        loop {
            let copied;
            (waiting, copied) = self.copy_one(waiting, copy);
            if !copied {
                waiting = self.given.wait(waiting).unwrap_or_else(PoisonError::into_inner);
            }
        }
    }
}

fn copy(piece: Piece) {
    heapfeed::written(piece.at, piece.len, piece.event);
}

/// The bytes sent for finished pages, and those of them the enqueuing
/// threads and the submissions copied; the bytes of finished pages no
/// context had filled, not sent.
static SENT: AtomicU64 = AtomicU64::new(0);
static BY_ENQUEUES: AtomicU64 = AtomicU64::new(0);
static BY_SUBMISSIONS: AtomicU64 = AtomicU64::new(0);
static UNFILLED: AtomicU64 = AtomicU64::new(0);
/// The enqueues' time with their pages, and the submissions' that found
/// copies left.
pub(crate) static ENQUEUES: Spans = Spans::NEW;
static SUBMISSIONS: Spans = Spans::NEW;

/// `bytes` of a finished page hold nothing and stay behind.
pub(crate) fn unfilled(bytes: usize) {
    UNFILLED.fetch_add(bytes as u64, Ordering::Relaxed);
}

/// The pages of an enqueue, before its lists are posted.
pub(crate) fn finished(pieces: &[Piece]) {
    let bytes: usize = pieces.iter().map(|p| p.len).sum();
    if bytes == 0 {
        return;
    }
    SENT.fetch_add(bytes as u64, Ordering::Relaxed);
    if bytes < FEW || !helpers() {
        BY_ENQUEUES.fetch_add(bytes as u64, Ordering::Relaxed);
        pieces.iter().for_each(|&p| copy(p));
        return;
    }
    COPIES.give(pieces);
}

/// Before any of a title submission's lists reaches the card.
fn before_lists() {
    let since = larp_gpu::play_profile::start();
    let settled = COPIES.settle(&|piece| {
        BY_SUBMISSIONS.fetch_add(piece.len as u64, Ordering::Relaxed);
        copy(piece);
    });
    if settled {
        SUBMISSIONS.add(since);
    }
}

/// Starts the helpers at the first call. Whether submissions wait for the
/// copies: without that nothing is left for later.
fn helpers() -> bool {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        for i in 0..HELPERS {
            // A submission copies what no helper does, so none is needed.
            let started = std::thread::Builder::new().name(format!("larp-pages-{i}")).spawn(|| {
                // A frame waits for them: they run at the level of the title's jobs.
                // SAFETY: a call on this thread's own pseudo-handle.
                unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
                COPIES.help(&copy)
            });
            if let Err(e) = started {
                tracing::warn!("finished pages: a helper did not start: {e}");
            }
        }
    });
    larp_core::submission::has_first()
}

/// Has every title submission wait for the copies left to the helpers.
pub(crate) fn install() {
    larp_core::submission::first(before_lists);
}

/// What the play log says of finished pages, per frame of `frames`.
pub(crate) fn report(frames: u64) -> String {
    let [sent, enqueues, submissions, unfilled] = [&SENT, &BY_ENQUEUES, &BY_SUBMISSIONS, &UNFILLED]
        .map(|c| c.swap(0, Ordering::Relaxed) as f64 / 1e6 / frames as f64);
    format!(
        "sent={sent:.2} (by enqueues {enqueues:.2}, by submissions {submissions:.2}) not_filled={unfilled:.2}; \
         count/ms_per_frame/max_ms: enqueues={} submissions_waiting={}",
        ENQUEUES.take(frames),
        SUBMISSIONS.take(frames),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    fn copies() -> &'static Copies {
        Box::leak(Box::new(Copies::NEW))
    }

    fn piece(at: usize, len: usize) -> Piece {
        Piece { at, len, event: Event::TransientRelease }
    }

    /// Pages are shared out in parts that cover them once and no more.
    #[test]
    fn a_submission_copies_all_that_no_helper_has() {
        let c = copies();
        assert!(!c.settle(&|_| panic!("nothing was given")));
        c.give(&[piece(0x1000, 2 * MOST + 5), piece(0x90_0000, 7)]);
        let seen = Mutex::new(Vec::new());
        assert!(c.settle(&|p| seen.lock().unwrap().push((p.at, p.len))));
        let want = [(0x1000, MOST), (0x1000 + MOST, MOST), (0x1000 + 2 * MOST, 5), (0x90_0000, 7)];
        assert_eq!(*seen.lock().unwrap(), want);
        assert!(!c.settle(&|_| panic!("all were copied")));
    }

    /// A submission does not go ahead of a piece a helper is copying.
    #[test]
    fn a_submission_waits_for_the_piece_a_helper_has() {
        let c = copies();
        let (begun, has_begun) = channel();
        let (go, may_go) = channel::<()>();
        let may_go = Mutex::new(may_go);
        static COPIED: AtomicBool = AtomicBool::new(false);
        std::thread::spawn(move || {
            c.help(&move |_| {
                begun.send(()).unwrap();
                may_go.lock().unwrap().recv().unwrap();
                COPIED.store(true, Ordering::SeqCst);
            })
        });
        c.give(&[piece(0, 1)]);
        has_begun.recv_timeout(Duration::from_secs(10)).unwrap();
        let (told, tell) = channel();
        std::thread::spawn(move || {
            assert!(c.settle(&|_| panic!("the helper has it")));
            told.send(COPIED.load(Ordering::SeqCst)).unwrap();
        });
        assert!(tell.recv_timeout(Duration::from_millis(100)).is_err());
        go.send(()).unwrap();
        assert!(tell.recv_timeout(Duration::from_secs(10)).unwrap());
    }

    /// With helpers and enqueues at once, each submission finds every byte
    /// given before it copied.
    #[test]
    fn no_submission_goes_ahead_of_its_pages() {
        const ROUNDS: usize = 2000;
        let c = copies();
        let done: &'static [AtomicU64] = Box::leak((0..ROUNDS).map(|_| AtomicU64::new(0)).collect());
        let copy = |p: Piece| {
            done[p.at / (4 * MOST)].fetch_add(p.len as u64, Ordering::Relaxed);
        };
        for _ in 0..HELPERS {
            std::thread::spawn(move || c.help(&copy));
        }
        for round in 0..ROUNDS {
            c.give(&[piece(round * 4 * MOST, 3 * MOST + 1)]);
            c.settle(&copy);
            assert_eq!(done[round].load(Ordering::Relaxed), (3 * MOST + 1) as u64, "round {round}");
        }
    }
}
