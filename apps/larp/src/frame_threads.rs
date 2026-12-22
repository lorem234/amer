//! The priority of the title threads a frame waits for. On the console the
//! render thread and the recording threads have processors the title's
//! background jobs stay off; here all of them share the host's, and in a
//! play recording the render thread got half of the time it could have run,
//! the recording threads about 60%.
//!
//! The render thread is raised above the jobs and the recording threads to
//! their level. With the play profile on, ten seconds with that and ten
//! without follow each other, and each is logged with its frames: the only
//! comparison at the same heat and in the same place.

use std::cell::Cell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, GetThreadPriority, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
    THREAD_PRIORITY_TIME_CRITICAL,
};

/// What `GetThreadPriority` returns when it fails.
const NO_PRIORITY: i32 = i32::MAX;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Thread {
    Render,
    Recording,
}

/// How a raised thread runs whose own priority is `own`: never lower.
fn raised(thread: Thread, own: i32) -> i32 {
    own.max(match thread {
        Thread::Render => THREAD_PRIORITY_TIME_CRITICAL,
        Thread::Recording => THREAD_PRIORITY_HIGHEST,
    })
}

/// The phase the threads follow: its number, and in the low bit whether
/// they are raised in it.
static PHASE: AtomicU32 = AtomicU32::new(1);

thread_local! {
    /// The phase this thread has the priority of, and as what.
    static FOLLOWED: Cell<Option<(u32, Thread)>> = const { Cell::new(None) };
    /// The priority the title gave this thread.
    static OWN: Cell<Option<i32>> = const { Cell::new(None) };
}

/// Called by each of those threads, about once a frame or more often: the
/// thread takes the phase's priority when the phase has changed.
pub(crate) fn follow(thread: Thread) {
    let phase = PHASE.load(Ordering::Relaxed);
    let followed = FOLLOWED.get();
    // The render thread records too.
    let thread = if matches!(followed, Some((_, Thread::Render))) { Thread::Render } else { thread };
    if followed == Some((phase, thread)) {
        return;
    }
    FOLLOWED.set(Some((phase, thread)));
    // SAFETY: calls on this thread's own pseudo-handle.
    let own = OWN.get().unwrap_or_else(|| unsafe { GetThreadPriority(GetCurrentThread()) });
    if own == NO_PRIORITY {
        return;
    }
    let to = if phase & 1 != 0 { raised(thread, own) } else { own };
    // SAFETY: as above.
    let set = unsafe { SetThreadPriority(GetCurrentThread(), to) } != 0;
    if OWN.replace(Some(own)).is_none() {
        let what = if thread == Thread::Render { "render" } else { "recording" };
        // SAFETY: no arguments.
        let id = unsafe { GetCurrentThreadId() };
        tracing::info!("title {what} thread {id}: priority {own} of its own, {to} now{}", if set { "" } else { " (refused)" });
    }
}

/// A thread of the layer's that a frame waits for runs at the level of the
/// title's jobs.
pub(crate) fn raise_own() {
    // SAFETY: a call on this thread's own pseudo-handle.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
}

/// One phase's length, and its beginning that is not counted (frames under
/// way when the priorities change).
const LENGTH: Duration = Duration::from_secs(10);
const UNCOUNTED: Duration = Duration::from_secs(1);

struct Trial {
    number: u32,
    began: Instant,
    /// The last counted frame's begin, the first's, the frames between.
    last: Option<Instant>,
    first: Option<Instant>,
    frames: u32,
    longest: Duration,
}

/// What a phase came to.
#[derive(Debug, PartialEq)]
struct Outcome {
    raised: bool,
    frames: u32,
    time: Duration,
    longest: Duration,
}

/// Raised, not, not, raised: what drifts evenly over the four (the heat)
/// weighs on both alike.
fn raised_in(number: u32) -> bool {
    matches!(number % 4, 0 | 3)
}

impl Trial {
    fn new(number: u32, now: Instant) -> Self {
        Trial { number, began: now, last: None, first: None, frames: 0, longest: Duration::ZERO }
    }

    /// A frame begins at `now`: the outcome of the phase it ends, if it does.
    fn frame(&mut self, now: Instant) -> Option<Outcome> {
        let since = now - self.began;
        if since < UNCOUNTED {
            return None;
        }
        if let Some(last) = self.last.replace(now) {
            self.frames += 1;
            self.longest = self.longest.max(now - last);
        }
        let first = *self.first.get_or_insert(now);
        if since < LENGTH {
            return None;
        }
        let outcome =
            Outcome { raised: raised_in(self.number), frames: self.frames, time: now - first, longest: self.longest };
        *self = Trial::new(self.number.wrapping_add(1), now);
        Some(outcome)
    }
}

/// On the render thread, once a frame.
pub(crate) fn render_frame() {
    static TRIAL: Mutex<Option<Trial>> = Mutex::new(None);
    if larp_gpu::play_profile::enabled() {
        let now = Instant::now();
        let mut trial = TRIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let trial = trial.get_or_insert_with(|| Trial::new(0, now));
        if let Some(o) = trial.frame(now) {
            PHASE.store(trial.number.wrapping_add(1) << 1 | u32::from(raised_in(trial.number)), Ordering::Relaxed);
            let seconds = o.time.as_secs_f64();
            tracing::info!(
                "frame threads' priority {}: {} frames in {seconds:.2} s, {:.2} fps, longest {:.1} ms",
                if o.raised { "raised" } else { "the title's" },
                o.frames,
                f64::from(o.frames) / seconds.max(1e-9),
                o.longest.as_secs_f64() * 1e3,
            );
        }
    }
    follow(Thread::Render);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_thread_is_lowered() {
        assert_eq!(raised(Thread::Recording, 0), THREAD_PRIORITY_HIGHEST);
        assert_eq!(raised(Thread::Recording, 15), 15);
        assert_eq!(raised(Thread::Render, 2), THREAD_PRIORITY_TIME_CRITICAL);
    }

    /// A phase counts the frames after its first second, and the four phases
    /// of a round weigh an even drift alike.
    #[test]
    fn a_phase_counts_its_frames() {
        let start = Instant::now();
        let mut trial = Trial::new(0, start);
        let mut outcomes = Vec::new();
        for i in 1..=1700u32 {
            outcomes.extend(trial.frame(start + Duration::from_millis(25) * i));
        }
        assert_eq!(outcomes.iter().map(|o| o.raised).collect::<Vec<_>>(), [true, false, false, true]);
        for o in &outcomes {
            assert_eq!((o.frames, o.time, o.longest), (360, Duration::from_secs(9), Duration::from_millis(25)));
        }
    }

    /// The thread's own priority comes back with the phase that has none
    /// raised.
    #[test]
    fn a_thread_goes_up_and_back() {
        // SAFETY: calls on the thread's own pseudo-handle.
        let now = || unsafe { GetThreadPriority(GetCurrentThread()) };
        std::thread::spawn(move || {
            let own = now();
            follow(Thread::Recording);
            assert_eq!(now(), THREAD_PRIORITY_HIGHEST);
            PHASE.store(2, Ordering::Relaxed);
            follow(Thread::Recording);
            assert_eq!(now(), own);
            PHASE.store(1, Ordering::Relaxed);
        })
        .join()
        .unwrap();
    }
}
