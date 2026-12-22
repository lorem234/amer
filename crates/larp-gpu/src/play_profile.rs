//! Opt-in counters for normal Play. No allocations or logging in measured
//! paths. Timings are elapsed time across threads, including preemption.
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

#[inline]
pub fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("LARP_LOREN_PROFILE").as_deref() == Ok("1"))
}

#[inline]
pub fn start() -> Option<Instant> {
    enabled().then(Instant::now)
}

#[repr(align(64))]
pub struct Timing {
    count: AtomicU64,
    total: AtomicU64,
    peak: AtomicU64,
    slow: AtomicU64,
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Sample {
    pub count: u64,
    pub ms: f64,
    pub max_ms: f64,
    pub slow: u64,
}

impl Timing {
    pub(crate) const NEW: Self = Self {
        count: AtomicU64::new(0), total: AtomicU64::new(0),
        peak: AtomicU64::new(0), slow: AtomicU64::new(0),
    };

    #[inline]
    pub fn finish(&self, start: Option<Instant>) {
        if let Some(t) = start {
            self.add(t.elapsed().as_nanos() as u64);
        }
    }

    fn add(&self, ns: u64) {
        self.count.fetch_add(1, Relaxed);
        self.total.fetch_add(ns, Relaxed);
        if ns > self.peak.load(Relaxed) {
            self.peak.fetch_max(ns, Relaxed);
        }
        if ns >= 2_000_000 {
            self.slow.fetch_add(1, Relaxed);
        }
    }

    // A concurrent completion can straddle adjacent intervals. Never wait
    // on the renderer, storage scheduler or pager to take a snapshot.
    pub(crate) fn take(&self) -> Sample {
        Sample {
            count: self.count.swap(0, Relaxed),
            ms: self.total.swap(0, Relaxed) as f64 / 1e6,
            max_ms: self.peak.swap(0, Relaxed) as f64 / 1e6,
            slow: self.slow.swap(0, Relaxed),
        }
    }
}

/// Sleeps of a view record's readers for a write under way
/// (`crate::descriptor` `read_record`), the rewrites of the title's shared
/// tables, and the waits for another thread's (the front end's
/// `global_table_bound`).
pub(crate) static RECORD_SLEEP: Timing = Timing::NEW;
pub static TABLE_REWRITE: Timing = Timing::NEW;
pub static TABLE_WAIT: Timing = Timing::NEW;
pub(crate) static CONSTANT_COPIES_SAVED: AtomicU64 = AtomicU64::new(0);
pub static QUEUE_FULL: Timing = Timing::NEW;
pub static QUEUED: Timing = Timing::NEW;
pub static READ: Timing = Timing::NEW;
// Storage service spans dispatch through destination write. The narrower
// phase samples below are nested in it. Mip landing is measured separately.
pub static SERVICE: Timing = Timing::NEW;
pub static INFLATE: Timing = Timing::NEW;
pub static INFLATE_REUSED_BYTES: AtomicU64 = AtomicU64::new(0);
pub static BCPACK: Timing = Timing::NEW;
pub static STORE: Timing = Timing::NEW;
pub static STATUS: Timing = Timing::NEW;
pub(crate) static BACKOFF: Timing = Timing::NEW;
pub(crate) static DISCARD: Timing = Timing::NEW;
pub(crate) static PAGER_LOCK: Timing = Timing::NEW;
pub static STAGING_BLOCKED: AtomicU64 = AtomicU64::new(0);
pub static NORMAL_READS: AtomicU64 = AtomicU64::new(0);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamKind {
    Title,
    Animation,
    Texture,
}

impl StreamKind {
    pub fn wait(self) -> &'static Timing {
        match self {
            Self::Title | Self::Animation => &TITLE_QUEUE,
            Self::Texture => &TEXTURE_QUEUE,
        }
    }
}

pub static POLLED_TITLE: Timing = Timing::NEW;
pub static ANIMATION_QUEUE: Timing = Timing::NEW;
pub static ANIMATION_DONE: Timing = Timing::NEW;
pub static ANIMATION_ADVANCED: AtomicU64 = AtomicU64::new(0);
pub static ANIMATION_FAILED: AtomicU64 = AtomicU64::new(0);
pub(crate) static CPU_MAPS: AtomicU64 = AtomicU64::new(0);
pub(crate) static CPU_PAGES: AtomicU64 = AtomicU64::new(0);
pub static POLLED_STATUS: Timing = Timing::NEW;
static TITLE_QUEUE: Timing = Timing::NEW;
static TEXTURE_QUEUE: Timing = Timing::NEW;
pub(crate) static PROTECTED_RANGES: AtomicU64 = AtomicU64::new(0);
pub(crate) static BIND_HINTS: AtomicU64 = AtomicU64::new(0);
pub static BACKLOG_READS: AtomicU64 = AtomicU64::new(0);
pub static OVERDUE_READS: AtomicU64 = AtomicU64::new(0);
pub static BUSY_READS: AtomicU64 = AtomicU64::new(0);
pub static JOINED_READS: AtomicU64 = AtomicU64::new(0);
pub static BURST_STARTS: AtomicU64 = AtomicU64::new(0);
pub static POLLED_STARTS: AtomicU64 = AtomicU64::new(0);
pub static SHORT_STARTS: AtomicU64 = AtomicU64::new(0);
pub(crate) static RETAINED_MIPS: AtomicU64 = AtomicU64::new(0);
pub(crate) static MAPPED_RETRIES: AtomicU64 = AtomicU64::new(0);
pub static LANDING: Timing = Timing::NEW;
pub(crate) static BUDGET_REFUSED: AtomicU64 = AtomicU64::new(0);
pub(crate) static ROOM_REFUSED: AtomicU64 = AtomicU64::new(0);
pub(crate) static MAPS_RESCUED: AtomicU64 = AtomicU64::new(0);
pub(crate) static IDLE_CARD_BYTES: AtomicU64 = AtomicU64::new(0);
pub(crate) static TIMEOUTS: AtomicU64 = AtomicU64::new(0);

pub(crate) fn report() {
    let mut parts = Vec::new();
    for (label, timing) in [
        ("pager_lock", &PAGER_LOCK), ("backoff", &BACKOFF), ("discard_wait", &DISCARD),
        ("queue_full", &QUEUE_FULL), ("queued", &QUEUED), ("read", &READ), ("status", &STATUS),
        ("service", &SERVICE), ("inflate", &INFLATE), ("bcpack", &BCPACK),
        ("store", &STORE), ("mip_landing", &LANDING),
        ("polled_title_queue", &POLLED_TITLE), ("polled_status", &POLLED_STATUS),
        ("title_queue", &TITLE_QUEUE), ("texture_queue", &TEXTURE_QUEUE),
        ("animation_queue", &ANIMATION_QUEUE), ("animation_done", &ANIMATION_DONE),
    ] {
        let x = timing.take();
        if x.count != 0 || x.ms > 0.0 {
            parts.push(format!("{label}={}/{:.2}/{:.2}/{}", x.count, x.ms, x.max_ms, x.slow));
        }
    }
    tracing::info!(
        budget_refused = BUDGET_REFUSED.swap(0, Relaxed), arena_refused = ROOM_REFUSED.swap(0, Relaxed),
        multi_maps_rescued = MAPS_RESCUED.swap(0, Relaxed), idle_card_bytes_released = IDLE_CARD_BYTES.swap(0, Relaxed),
        constant_copies_saved = CONSTANT_COPIES_SAVED.swap(0, Relaxed),
        inflate_reused_bytes = INFLATE_REUSED_BYTES.swap(0, Relaxed),
        normal_priority_reads = NORMAL_READS.swap(0, Relaxed), expedited_reads = SHORT_STARTS.swap(0, Relaxed),
        gpu_ranges_excluded = PROTECTED_RANGES.swap(0, Relaxed),
        pipeline_bind_hints = BIND_HINTS.swap(0, Relaxed),
        backlog_reads = BACKLOG_READS.swap(0, Relaxed), overdue_reads = OVERDUE_READS.swap(0, Relaxed),
        expedited_animation = ANIMATION_ADVANCED.swap(0, Relaxed),
        failed_animation = ANIMATION_FAILED.swap(0, Relaxed),
        cpu_maps_rescued = CPU_MAPS.swap(0, Relaxed),
        cpu_pages_borrowed = CPU_PAGES.swap(0, Relaxed),
        busy_batch_fallbacks = BUSY_READS.swap(0, Relaxed),
        file_reads_saved = JOINED_READS.swap(0, Relaxed),
        delayed_burst_reads = BURST_STARTS.swap(0, Relaxed),
        expedited_polled_title_reads = POLLED_STARTS.swap(0, Relaxed),
        retained_mip_chains = RETAINED_MIPS.swap(0, Relaxed), mapped_geometry_retries = MAPPED_RETRIES.swap(0, Relaxed),
        backoff_timeouts = TIMEOUTS.swap(0, Relaxed), staging_blocked = STAGING_BLOCKED.swap(0, Relaxed),
        "streaming profile (count/total_ms/max_ms/at_least_2ms): {}", parts.join(" ")
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interval_separates_slow_events_and_resets() {
        let t = Timing::NEW;
        t.finish(None);
        t.add(500_000);
        t.add(3_500_000);
        t.add(2_000_000);
        assert_eq!(t.take(), Sample { count: 3, ms: 6.0, max_ms: 3.5, slow: 2 });
        assert_eq!(t.take(), Sample::default());
    }
}
