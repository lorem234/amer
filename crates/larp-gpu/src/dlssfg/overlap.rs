//! Limits for the simulation thread only. Queue dependencies and the fences
//! protecting per-frame resources are independent of this decision.
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cap {
    Off,
    One,
    Adaptive,
}

impl Cap {
    fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "0" | "off" | "false" | "no" => Self::Off,
            "adaptive" => Self::Adaptive,
            _ => Self::One,
        }
    }

    pub(crate) fn configured() -> Self {
        static CAP: OnceLock<Cap> = OnceLock::new();
        *CAP.get_or_init(|| {
            let cap = Self::parse(&std::env::var("LARP_FG_FENCE_CAP").unwrap_or_default());
            tracing::info!(?cap, "frame generation: pre-tick GPU fence policy (LARP_FG_FENCE_CAP)");
            cap
        })
    }
}

pub(super) struct Controller {
    overlap: bool,
    streak: u8,
    cooldown: u8,
    waits: u32,
    wait_us: u64,
}

impl Controller {
    pub(super) const NEW: Self = Self {
        overlap: false, streak: 0, cooldown: 0, waits: 0, wait_us: 0,
    };

    pub(super) fn depth(&self) -> u8 {
        if self.overlap { 2 } else { 1 }
    }

    /// A reset, replacement fence or restarted sequence invalidates both
    /// the earlier checkpoint and the measurements used to select it.
    pub(super) fn checkpoint(&mut self, prior: Option<u64>, next: u64, reset: bool) -> Option<u64> {
        let previous = prior.filter(|&v| !reset && v > 0 && v < next);
        if previous.is_none() {
            *self = Self::NEW;
        }
        previous
    }

    pub(super) fn target(&self, latest: u64, previous: Option<u64>) -> u64 {
        if self.overlap && let Some(value) = previous && value > 0 && value < latest {
            return value;
        }
        latest
    }

    pub(super) fn wait(&mut self, us: u64) {
        // A long stall is not evidence that starting earlier will help.
        // If even the older fence takes two full 30 Hz frames, stop
        // running ahead immediately rather than waiting for a meter tick.
        if us >= 100_000 || (self.overlap && us >= 66_667) {
            self.recover();
        } else if us >= 500 {
            self.waits += 1;
            self.wait_us += us;
        }
    }

    fn recover(&mut self) {
        *self = Self { cooldown: 3, ..Self::NEW };
    }

    /// One meter interval (normally one second). A single spike cannot open
    /// the queue. Use separate entry and exit thresholds to avoid flapping.
    pub(super) fn second(&mut self, frames: f64, fps: f64, busy: Option<f64>, room: bool) {
        let waits = std::mem::take(&mut self.waits);
        let wait_ms = std::mem::take(&mut self.wait_us) as f64 / 1000.0 / frames.max(1.0);
        let Some(busy) = busy else { return self.recover() };
        if !room || !fps.is_finite() || fps < 8.0 || !(25.0..=100.0).contains(&busy) {
            return self.recover();
        }
        if self.cooldown != 0 {
            self.cooldown -= 1;
            return;
        }
        // Saturation at depth one already prevents admission. Do not
        // restart a three-second cooldown every second in a GPU-heavy
        // scene. Two fresh samples are still required after it clears.
        if self.overlap && (busy >= 98.0 || (busy >= 96.0 && wait_ms >= 4.0)) {
            *self = Self::NEW;
            return;
        }
        let change = if self.overlap {
            // Prefer the lower latency at the target, or if even the older
            // fence is regularly blocking the simulation.
            fps >= 29.5 || busy >= 96.0 || (busy >= 90.0 && wait_ms >= 4.0)
        } else {
            fps < 29.0 && busy < 93.0 && wait_ms >= 2.0 && f64::from(waits) >= frames * 0.2
        };
        self.streak = if change { self.streak + 1 } else { 0 };
        if self.streak >= 2 {
            if self.overlap {
                self.recover();
            } else {
                self.overlap = true;
                self.streak = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocked(c: &mut Controller) {
        for _ in 0..10 {
            c.wait(15_000);
        }
        c.second(20.0, 20.0, Some(76.0), true);
    }

    #[test]
    fn adaptive_is_opt_in() {
        for value in ["0", "Off", "false", " no "] {
            assert_eq!(Cap::parse(value), Cap::Off);
        }
        for value in ["", "1", "on", "unknown"] {
            assert_eq!(Cap::parse(value), Cap::One);
        }
        assert_eq!(Cap::parse(" Adaptive "), Cap::Adaptive);
    }

    #[test]
    fn overlaps_only_after_repeated_waits_and_never_skips_both_frames() {
        let mut c = Controller::NEW;
        blocked(&mut c);
        assert_eq!(c.target(23, Some(19)), 23);
        blocked(&mut c);
        assert_eq!(c.target(23, Some(19)), 19);
        for prior in [None, Some(0), Some(23), Some(24)] {
            assert_eq!(c.target(23, prior), 23);
        }
        c.second(30.0, 30.0, Some(85.0), true);
        assert_eq!(c.depth(), 2);
        c.second(30.0, 30.0, Some(85.0), true);
        assert_eq!(c.depth(), 1);
        blocked(&mut c);
        blocked(&mut c);
        assert_eq!(c.depth(), 1);
    }

    #[test]
    fn resets_and_timeline_changes_discard_overlap_history() {
        for (prior, reset) in [(None, false), (Some(23), false), (Some(40), false), (Some(19), true)] {
            let mut c = Controller::NEW;
            blocked(&mut c);
            blocked(&mut c);
            assert_eq!(c.checkpoint(Some(15), 19, false), Some(15));
            assert_eq!(c.depth(), 2);
            assert_eq!(c.checkpoint(prior, 23, reset), None);
            assert_eq!(c.depth(), 1);
            blocked(&mut c);
            assert_eq!(c.depth(), 1);
        }
    }

    #[test]
    fn isolated_spikes_and_tiny_waits_do_not_open_the_queue() {
        let mut c = Controller::NEW;
        for _ in 0..6 {
            c.wait(60_000);
            for _ in 0..19 {
                c.wait(20);
            }
            c.second(20.0, 20.0, Some(72.0), true);
            assert_eq!(c.depth(), 1);
        }
    }

    #[test]
    fn sustained_saturation_does_not_delay_reentry_when_load_changes() {
        let mut c = Controller::NEW;
        for _ in 0..6 {
            for _ in 0..18 {
                c.wait(12_000);
            }
            c.second(24.0, 24.0, Some(99.0), true);
            assert_eq!(c.depth(), 1);
        }
        blocked(&mut c);
        assert_eq!(c.depth(), 1);
        blocked(&mut c);
        assert_eq!(c.depth(), 2);
        c.second(23.0, 23.0, Some(97.0), true);
        assert_eq!(c.depth(), 2);
        c.second(23.0, 23.0, Some(84.0), true);
        assert_eq!(c.depth(), 2);
        for _ in 0..2 {
            c.second(23.0, 23.0, Some(97.0), true);
        }
        assert_eq!(c.depth(), 1);
    }

    #[test]
    fn older_fence_stalls_override_smoothing() {
        let mut c = Controller::NEW;
        blocked(&mut c);
        blocked(&mut c);
        c.wait(67_000);
        assert_eq!(c.depth(), 1);
        for _ in 0..3 {
            blocked(&mut c);
        }
        assert_eq!(c.depth(), 1);
        blocked(&mut c);
        blocked(&mut c);
        assert_eq!(c.depth(), 2);
        for _ in 0..10 {
            c.wait(10_000);
        }
        c.second(20.0, 20.0, Some(96.0), true);
        assert_eq!(c.depth(), 1);
    }

    #[test]
    fn pressure_stalls_and_missing_data_restore_the_latest_fence() {
        for (busy, room) in [(Some(98.0), true), (Some(70.0), false), (None, true), (Some(10.0), true)] {
            let mut c = Controller::NEW;
            blocked(&mut c);
            blocked(&mut c);
            assert_eq!(c.depth(), 2);
            c.second(20.0, 20.0, busy, room);
            assert_eq!(c.depth(), 1);
        }
        let mut c = Controller::NEW;
        blocked(&mut c);
        blocked(&mut c);
        c.wait(150_000);
        assert_eq!(c.depth(), 1);
    }
}
