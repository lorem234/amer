//! Memory admission shared by the pager and the discrete-GPU copy path.
//! No D3D objects here: these invariants can be tested without a GPU.

/// Optional local copies not yet accounted for by the last system sample.
/// All accesses use cardmem's existing sample lock. A driver call can cross
/// a frame boundary, so in-flight charges must survive a sample refresh.
#[derive(Debug, Default)]
pub(crate) struct CopyCharges {
    pending: u64,
    placed: u64,
}

impl CopyCharges {
    pub(crate) const fn new() -> Self {
        Self {
            pending: 0,
            placed: 0,
        }
    }

    pub(crate) fn refresh(&mut self) {
        self.placed = 0;
    }

    pub(crate) fn total(&self) -> u64 {
        self.pending + self.placed
    }

    /// Charge before releasing the sample lock. Never allocate under it.
    pub(crate) fn reserve(&mut self, bytes: u64, available: u64) -> bool {
        if bytes > available.saturating_sub(self.total()) {
            return false;
        }
        self.pending += bytes;
        true
    }

    /// Failure returns headroom. A success stays charged until the next
    /// sample, even if the allocation started in an earlier frame.
    pub(crate) fn finish(&mut self, bytes: u64, made: bool) {
        self.pending -= bytes;
        if made {
            self.placed += bytes;
        }
    }
}

/// Blocks in a map are charged only at success. Small pages on the CPU
/// and GPU may not share slots, even when their combined size is < 64 KiB.
pub(crate) fn page_fits(used: u64, budget: u64, pending_blocks: u64, page: u64) -> bool {
    page <= budget.saturating_sub(used).saturating_sub(pending_blocks)
}

/// Never publish a stale reduction: between the frame sample and the
/// pager lock another thread may have changed the ceiling or filled it.
pub(crate) fn can_publish(sampled: u64, proposed: u64, current: u64, live: u64) -> bool {
    sampled == current && proposed >= live
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1 << 20;
    const PAGE: u64 = 64 << 10;

    #[test]
    fn two_workers_cannot_spend_the_last_headroom_twice() {
        let charges = std::sync::Mutex::new(CopyCharges::new());
        let gate = std::sync::Barrier::new(2);
        std::thread::scope(|s| {
            let reserve = || {
                gate.wait();
                charges.lock().unwrap().reserve(64 * MIB, 96 * MIB)
            };
            let a = s.spawn(reserve);
            let b = s.spawn(reserve);
            assert_ne!(a.join().unwrap(), b.join().unwrap());
        });
        assert_eq!(charges.lock().unwrap().total(), 64 * MIB);
    }

    #[test]
    fn failed_allocations_and_refreshes_preserve_other_workers() {
        let mut c = CopyCharges::new();
        assert!(c.reserve(32, 128));
        assert!(c.reserve(64, 128));
        c.finish(32, true);
        c.refresh();
        assert_eq!(c.total(), 64);
        assert!(c.reserve(64, 128));
        c.finish(64, false);
        assert_eq!(c.total(), 64);
        c.finish(64, true);
        assert!(!c.reserve(65, 128));
        c.refresh();
        assert!(c.reserve(128, 128));
        c.finish(128, false);
        assert_eq!(c.total(), 0);
    }

    #[test]
    fn budget_cuts_and_large_requests_do_not_wrap() {
        let mut c = CopyCharges::new();
        assert!(c.reserve(u64::MAX, u64::MAX));
        assert!(!c.reserve(1, u64::MAX));
        assert!(!c.reserve(1, 1));
        c.finish(u64::MAX, true);
        c.refresh();
        assert_eq!(c.total(), 0);
    }

    #[test]
    fn mixed_map_cannot_spend_the_blocks_with_separate_small_pages() {
        // One 64 KiB block and 4 KiB each of CPU and GPU need three
        // pages, despite the title's two-page packed estimate.
        assert!(page_fits(0, 2 * PAGE, PAGE, PAGE));
        assert!(!page_fits(PAGE, 2 * PAGE, PAGE, PAGE));
        assert!(page_fits(PAGE, 3 * PAGE, PAGE, PAGE));
        assert!(!page_fits(3 * PAGE, 2 * PAGE, 0, PAGE));
        assert!(!page_fits(1, u64::MAX, u64::MAX, PAGE));
    }

    #[test]
    fn stale_shrink_cannot_cross_a_concurrent_allocation() {
        let old = 2944 * MIB;
        let next = old - 32 * MIB;
        assert!(can_publish(old, next, old, next));
        assert!(!can_publish(old, next, old, next + PAGE));
        assert!(!can_publish(old, next, old + PAGE, next));
        assert!(can_publish(old, old + 32 * MIB, old, old));
    }
}
