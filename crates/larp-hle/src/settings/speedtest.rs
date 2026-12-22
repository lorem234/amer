//! The speed test (F12): which of the title's own graphics settings cost
//! frame rate on this computer, measured while the player stands still.
//!
//! Every step puts about half of [`CANDIDATES`] at their cheaper value for
//! [`STEP`] and times the title's frames. The halves follow a two-level
//! screening design ([`lowered`]), so each setting's effect comes from all
//! [`RUNS`] steps and not from the few that changed it alone. The settings
//! that gained clearly more than the noise are then switched on together
//! against the player's own ([`CHECKS`]); if they are faster they stay on
//! for this run and F12 switches between the two.
//!
//! Nothing is written to the settings file: a change goes to the title the
//! way the menu's does (`Opt::queued`), and only settings the title takes
//! while it runs are tried. The title's next start has the player's own.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use larp_gpu::overlay::{self, Band, Panel, Row, Span, Tone};

use super::{Pick, QUEUED, State};

/// The settings tried: key, cheaper value, and whether that value is the
/// larger number. Left out: what makes the renderer's resources anew
/// (`When::Reset`), textures, the queues the title submits to, and
/// `object_detail_distance` (the title keeps a second copy of it).
const CANDIDATES: [(&str, &str, bool); 31] = [
    ("lighting_quality", "low", false),
    ("particle_quality", "low", false),
    ("tessellation", "low", false),
    ("water_quality", "low", false),
    ("alpha_transmission", "low", false),
    ("bvh_quality", "low", false),
    ("decal_quality", "low", false),
    ("directional_screen_space_shadow_quality", "0", false),
    ("fur_display_quality", "low", false),
    ("grass_lod", "0.5", false),
    ("hair_simulation_quality", "low", false),
    ("small_cull_threshold", "2", true),
    ("pom_quality", "low", false),
    ("rt_directional_shadows", "low", false),
    ("rt_local_shadows", "low", false),
    ("rt_lod_light_shadows", "off", false),
    ("rt_dynamic_shadows", "off", false),
    ("shadow_alpha_shadow_quality", "low", false),
    ("shadow_alpha_tinted_shadows", "off", false),
    ("shadow_grass_shadows", "low", false),
    ("shadow_long_shadows", "off", false),
    ("shadow_particle_shadows", "off", false),
    ("ssro_sample_count", "1", false),
    ("tree_quality", "low", false),
    ("tree_tessellation_enabled", "off", false),
    ("imposter_quality", "low", false),
    ("vehicle_lod_bias", "-0.5", false),
    ("vehicle_hd_count", "1", false),
    ("world_height_shadow_quality", "0", false),
    ("vrs_enabled", "on", true),
    ("timecycle_quality", "low", false),
];

/// Steps of the screening: a 32-run two-level design and its mirror image,
/// which keeps a setting's own effect apart from those of pairs.
const RUNS: usize = 64;
/// Whether each step of the check has the faster settings on: as many with
/// as without, neither side earlier than the other on average.
const CHECKS: [bool; 12] = [true, false, false, true, false, true, true, false, true, false, false, true];
/// A step: the title settles for the first part, the rest is timed.
const SETTLE: Duration = Duration::from_millis(2000);
const STEP: Duration = Duration::from_millis(5000);
/// A change the title has not taken by now ends the test.
const TAKEN_BY: Duration = Duration::from_secs(10);
/// Fewer timed frames than this (a loading screen, a pause): the step again.
const FRAMES: usize = 24;
const TRIES: u32 = 4;
/// What a setting must gain to be kept: this share of the frame time, and
/// this many standard errors.
const LEAST: f64 = 0.005;
const ERRORS: f64 = 2.5;
/// How long a result stays on the screen.
const SHOWN: Duration = Duration::from_secs(20);

/// Whether step `run` of the design puts setting `factor` at its cheaper
/// value. Step 0 lowers none, step 32 all.
fn lowered(run: usize, factor: usize) -> bool {
    let odd = (run % 32 & (factor + 1)).count_ones() % 2 == 1;
    odd != (run >= 32)
}

/// The design's steps shuffled (the same way every time), so that a street
/// slowly filling up is not taken for a setting's effect.
fn order() -> [u8; RUNS] {
    let mut order: [u8; RUNS] = std::array::from_fn(|i| i as u8);
    let mut seed = 0x2545_F491_4F6C_DD1D_u64;
    for i in (1..RUNS).rev() {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        order.swap(i, (seed % (i as u64 + 1)) as usize);
    }
    order
}

/// Each setting's effect on the logarithm of the frame time (below 0:
/// faster) and their common standard error, from the frame times by step of
/// the design.
fn effects(times: &[f64; RUNS], factors: usize) -> (Vec<f64>, f64) {
    let logs = times.map(f64::ln);
    let mean = logs.iter().sum::<f64>() / RUNS as f64;
    let sign = |run, factor| if lowered(run, factor) { 1.0 } else { -1.0 };
    let effects: Vec<f64> = (0..factors)
        .map(|f| logs.iter().enumerate().map(|(run, y)| sign(run, f) * y).sum::<f64>() / (RUNS / 2) as f64)
        .collect();
    let rest: f64 = logs
        .iter()
        .enumerate()
        .map(|(run, y)| (y - mean - effects.iter().enumerate().map(|(f, e)| sign(run, f) * e / 2.0).sum::<f64>()).powi(2))
        .sum();
    let error = (rest / (RUNS - 1 - factors) as f64).sqrt() * 2.0 / (RUNS as f64).sqrt();
    (effects, error)
}

/// The mean without the shortest and longest tenth, so one hitch does not
/// decide a step.
fn trimmed(times: &mut [f64]) -> f64 {
    times.sort_unstable_by(f64::total_cmp);
    let cut = times.len() / 10;
    let kept = &times[cut..times.len() - cut];
    kept.iter().sum::<f64>() / kept.len() as f64
}

enum Phase {
    Screen,
    Check,
    /// Over: the faster settings are on (true) or the player's own.
    Over(bool),
}

struct Test {
    /// Index of the option and of its cheaper choice.
    factors: Vec<(usize, usize)>,
    phase: Phase,
    /// The step of the phase, and how often it was begun again.
    step: usize,
    tries: u32,
    since: Instant,
    last: Instant,
    /// Timed frames of the step, ms, and the totals when timing began.
    frames: Vec<f64>,
    totals: Option<[u64; 3]>,
    /// By step of the design.
    screened: [f64; RUNS],
    checked: Vec<f64>,
    winners: Vec<usize>,
}

/// What the screen is to show after a frame.
#[derive(Debug, PartialEq)]
enum Say {
    Nothing,
    Lines(Vec<String>),
    Hide,
}

impl Test {
    /// The candidates that are not at their cheaper value already, and the
    /// first step's settings queued; `None` before the title has settings.
    fn start(s: &mut State, now: Instant) -> Option<Test> {
        if !s.live || !s.applied {
            return None;
        }
        let (mut factors, mut said) = (Vec::new(), Vec::new());
        for (key, text, up) in CANDIDATES {
            let Some(o) = s.opts.iter().position(|o| o.def.key == key) else { continue };
            let opt = &s.opts[o];
            let Some(choice) = opt.def.choices.iter().position(|c| c.text == text) else { continue };
            let Some(own) = opt.wanted.map(|i| opt.def.choices[i].value).or(opt.title) else { continue };
            let cheaper = opt.def.choices[choice].value;
            let room = if up { own < cheaper } else { own > cheaper };
            let tried = room && opt.env.is_none();
            said.push(format!("{key} {}{}", opt.number(own), if tried { format!(" -> {text}") } else { " (left)".to_owned() }));
            if tried {
                factors.push((o, choice));
            }
        }
        println!("speed test     started, {} settings to try: {}", factors.len(), said.join(", "));
        if factors.is_empty() {
            return None;
        }
        let mut test = Test {
            factors,
            phase: Phase::Screen,
            step: 0,
            tries: 0,
            since: now,
            last: now,
            frames: Vec::new(),
            totals: None,
            screened: [0.0; RUNS],
            checked: Vec::new(),
            winners: Vec::new(),
        };
        test.begin(s, now);
        Some(test)
    }

    fn on(&self, factor: usize) -> bool {
        match self.phase {
            Phase::Screen => lowered(usize::from(order()[self.step]), factor),
            Phase::Check => CHECKS[self.step] && self.winners.contains(&factor),
            Phase::Over(faster) => faster && self.winners.contains(&factor),
        }
    }

    /// Queues the settings of the step now due.
    fn begin(&mut self, s: &mut State, now: Instant) {
        (self.since, self.last, self.totals) = (now, now, None);
        self.frames.clear();
        let mut any = false;
        for (f, &(o, choice)) in self.factors.iter().enumerate() {
            let pick: Pick = if self.on(f) { Some(choice) } else { s.opts[o].wanted };
            let opt = &mut s.opts[o];
            if opt.running != pick || opt.queued.is_some() {
                opt.queued = Some(pick);
                any = true;
            }
        }
        if any {
            QUEUED.store(true, Ordering::Release);
        }
    }

    fn end(&mut self, s: &mut State, now: Instant, faster: bool) {
        self.phase = Phase::Over(faster);
        self.begin(s, now);
    }

    fn running(&self) -> bool {
        !matches!(self.phase, Phase::Over(_))
    }

    fn names(&self, s: &State, which: impl Fn(usize) -> bool) -> String {
        let names: Vec<&str> =
            self.factors.iter().enumerate().filter(|(f, _)| which(*f)).map(|(_, &(o, _))| s.opts[o].def.key).collect();
        if names.is_empty() { "none".to_owned() } else { names.join(" ") }
    }

    fn progress(&self) -> Say {
        let done = if matches!(self.phase, Phase::Check) { RUNS + self.step } else { self.step };
        let left = (RUNS + CHECKS.len() - done) as u64 * STEP.as_secs();
        Say::Lines(vec![
            format!("Speed test {} / {}", done + 1, RUNS + CHECKS.len()),
            format!("Stand still, about {}:{:02} left. F12 stops.", left / 60, left % 60),
        ])
    }

    /// F12: stops a test, else switches between the two sets of settings.
    fn pressed(&mut self, s: &mut State, now: Instant) -> Say {
        match self.phase {
            Phase::Over(faster) => {
                self.end(s, now, !faster);
                println!("speed test     F12: {}", if faster { "the player's own settings" } else { "the faster settings" });
                Say::Lines(vec![if faster { "Your own settings" } else { "Faster settings" }.to_owned(), "F12 switches.".to_owned()])
            }
            _ => self.stop(s, now, "stopped"),
        }
    }

    fn stop(&mut self, s: &mut State, now: Instant, why: &str) -> Say {
        self.winners.clear();
        self.end(s, now, false);
        println!("speed test     {why}, the player's own settings are back");
        Say::Lines(vec![format!("Speed test {why}"), "Your own settings are back.".to_owned()])
    }

    /// One of the title's frames; `totals` gives the process's CPU time
    /// (100 ns), the card's idle time (us) and the draws so far.
    fn frame(&mut self, s: &mut State, now: Instant, totals: impl Fn() -> [u64; 3]) -> Say {
        let ms = now.saturating_duration_since(self.last).as_secs_f64() * 1000.0;
        self.last = now;
        let elapsed = now.saturating_duration_since(self.since);
        if !self.running() {
            return if elapsed >= SHOWN { Say::Hide } else { Say::Nothing };
        }
        if self.totals.is_none() {
            let waiting = self.factors.iter().any(|&(o, _)| s.opts[o].queued.is_some());
            if waiting && elapsed >= TAKEN_BY {
                return self.stop(s, now, "stopped (the game took no change)");
            }
            if elapsed >= SETTLE && !waiting {
                self.totals = Some(totals());
                // The timed part is as long however late the title took it.
                self.since = now.checked_sub(SETTLE).unwrap_or(now);
            }
            return Say::Nothing;
        }
        self.frames.push(ms);
        if elapsed < STEP {
            return Say::Nothing;
        }
        if self.frames.len() < FRAMES {
            self.tries += 1;
            if self.tries >= TRIES {
                return self.stop(s, now, "stopped (too few frames)");
            }
            self.begin(s, now);
            return self.progress();
        }
        self.tries = 0;
        let n = self.frames.len() as f64;
        let time = trimmed(&mut self.frames);
        let (then, end) = (self.totals.unwrap_or_default(), totals());
        let [cpu, idle, draws] = std::array::from_fn(|i| end[i].saturating_sub(then[i]) as f64 / n);
        println!(
            "speed test     {} {}: {time:.2} ms/frame, {n} frames, CPU {:.1} ms, card idle {:.2} ms, {draws:.0} draws; lowered: {}",
            if matches!(self.phase, Phase::Check) { "check" } else { "step" },
            self.step + 1,
            cpu / 10_000.0,
            idle / 1000.0,
            self.names(s, |f| self.on(f)),
        );
        if matches!(self.phase, Phase::Check) {
            self.checked.push(time);
            self.step += 1;
            if self.step == CHECKS.len() {
                return self.verdict(s, now);
            }
        } else {
            self.screened[usize::from(order()[self.step])] = time;
            self.step += 1;
            if self.step == RUNS {
                self.pick(s);
                if self.winners.is_empty() {
                    self.end(s, now, false);
                    println!("speed test     no setting gained more than the noise");
                    return Say::Lines(vec!["Speed test done".to_owned(), "No setting made the game clearly faster.".to_owned()]);
                }
                (self.phase, self.step) = (Phase::Check, 0);
            }
        }
        self.begin(s, now);
        self.progress()
    }

    /// The settings whose gain stands clear of the noise.
    fn pick(&mut self, s: &State) {
        let (effects, error) = effects(&self.screened, self.factors.len());
        println!("speed test     change of the frame time by setting, each +-{:.2}% (one standard error):", error * 100.0);
        for (&(o, choice), e) in self.factors.iter().zip(&effects) {
            println!("speed test       {:+.2}% {} {}", e.exp_m1() * 100.0, s.opts[o].def.key, s.opts[o].def.choices[choice].text);
        }
        self.winners = (0..effects.len()).filter(|&f| -effects[f] >= LEAST && -effects[f] >= ERRORS * error).collect();
        println!("speed test     faster by more than the noise: {}", self.names(s, |f| self.winners.contains(&f)));
    }

    /// The faster settings against the player's own.
    fn verdict(&mut self, s: &mut State, now: Instant) -> Say {
        let mean = |on: bool| {
            let logs: Vec<f64> = self.checked.iter().zip(CHECKS).filter(|(_, c)| *c == on).map(|(t, _)| t.ln()).collect();
            1000.0 / (logs.iter().sum::<f64>() / logs.len() as f64).exp()
        };
        let (own, faster) = (mean(false), mean(true));
        let gain = (faster / own - 1.0) * 100.0;
        println!("speed test     check: {own:.1} fps with the player's own settings, {faster:.1} with the faster ones ({gain:+.1}%)");
        if faster <= own {
            self.winners.clear();
            self.end(s, now, false);
            return Say::Lines(vec!["Speed test done".to_owned(), "No setting made the game clearly faster.".to_owned()]);
        }
        self.end(s, now, true);
        Say::Lines(vec![
            format!("Faster settings on: {own:.1} -> {faster:.1} FPS ({gain:+.0}%)"),
            "F12 switches between these and your own.".to_owned(),
        ])
    }
}

static TEST: Mutex<Option<Test>> = Mutex::new(None);
/// Something for [`frame`] to do: a test, a result on the screen, a press.
static BUSY: AtomicBool = AtomicBool::new(false);
static PRESSED: AtomicBool = AtomicBool::new(false);

/// F12 seen held or not: a press starts the test, stops it, or switches.
pub fn key(held: bool) {
    static HELD: AtomicBool = AtomicBool::new(false);
    if HELD.swap(held, Ordering::AcqRel) != held && held && !super::menu_open() {
        PRESSED.store(true, Ordering::Release);
        BUSY.store(true, Ordering::Release);
    }
}

/// Once a frame of the title, before the queued changes are given to it.
pub(super) fn frame() {
    if !BUSY.load(Ordering::Acquire) {
        return;
    }
    let mut test = TEST.lock().unwrap_or_else(|e| e.into_inner());
    let mut guard = super::state();
    let Some(s) = guard.as_mut() else { return };
    let now = Instant::now();
    let say = if PRESSED.swap(false, Ordering::AcqRel) {
        match test.as_mut().filter(|t| t.running() || !t.winners.is_empty()) {
            Some(t) => t.pressed(s, now),
            None => {
                *test = Test::start(s, now);
                test.as_ref().map_or(Say::Hide, Test::progress)
            }
        }
    } else {
        match test.as_mut() {
            Some(t) if t.running() && super::menu_open() => t.stop(s, now, "stopped (menu opened)"),
            Some(t) => t.frame(s, now, larp_gpu::work_totals),
            None => Say::Hide,
        }
    };
    drop(guard);
    match say {
        Say::Nothing => {}
        Say::Lines(lines) => overlay::show_at_top(panel(&lines)),
        Say::Hide => {
            BUSY.store(PRESSED.load(Ordering::Acquire), Ordering::Release);
            overlay::hide_top();
        }
    }
}

fn panel(lines: &[String]) -> Panel {
    let row = |(i, text): (usize, &String)| Row {
        band: Band::Plain,
        spans: vec![Span { column: 0, text: text.clone(), tone: if i == 0 { Tone::Value } else { Tone::Text } }],
    };
    Panel { columns: 40, rows: lines.iter().enumerate().map(row).collect() }.fit(40)
}

#[cfg(test)]
mod tests {
    use super::*;
    use larp_game::settings::{SETTINGS, When};

    fn fake() -> State {
        let opts = SETTINGS
            .iter()
            .map(|def| {
                // At the dearest value the option has.
                let up = CANDIDATES.iter().any(|c| c.0 == def.key && c.2);
                let values = def.choices.iter().map(|c| c.value);
                let title = if up { values.fold(f64::MAX, f64::min) } else { values.fold(f64::MIN, f64::max) };
                super::super::Opt { def, wanted: None, running: None, queued: None, title: Some(title), env: None }
            })
            .collect();
        State {
            path: "unused".into(),
            file: super::super::file::File::parse(""),
            opts,
            menu: Default::default(),
            manager: None,
            live: true,
            applied: true,
        }
    }

    /// Plays the title at `ms` a frame until the test is over: takes the
    /// queued changes as `asking` does.
    fn play(s: &mut State, test: &mut Test, mut ms: impl FnMut(&State, u32) -> f64) -> Say {
        let mut now = test.since;
        for i in 0..200_000 {
            for o in &mut s.opts {
                if let Some(pick) = o.queued.take() {
                    o.running = pick;
                }
            }
            now += Duration::from_secs_f64(ms(s, i) / 1000.0);
            let say = test.frame(s, now, || [0; 3]);
            if !test.running() {
                return say;
            }
        }
        panic!("the test did not end");
    }

    fn is_lowered(s: &State, key: &str) -> bool {
        s.opts.iter().any(|o| o.def.key == key && o.running.is_some())
    }

    /// A few percent of noise, the same every time.
    fn noise(i: u32) -> f64 {
        let x = u64::from(i).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        1.0 + ((x >> 40) as f64 / (1u64 << 24) as f64 - 0.5) * 0.2
    }

    #[test]
    fn every_candidate_is_an_option_the_title_takes_while_it_runs() {
        for (key, text, _) in CANDIDATES {
            let def = SETTINGS.iter().find(|d| d.key == key).unwrap_or_else(|| panic!("{key}"));
            assert!(def.when == When::Now && def.target.in_block(), "{key}");
            assert!(def.choices.iter().any(|c| c.text == text), "{key} {text}");
        }
    }

    #[test]
    fn the_design_is_balanced_and_keeps_every_two_settings_apart() {
        for a in 0..CANDIDATES.len() {
            assert_eq!((0..RUNS).filter(|&r| lowered(r, a)).count(), RUNS / 2);
            for b in 0..a {
                assert_eq!((0..RUNS).filter(|&r| lowered(r, a) == lowered(r, b)).count(), RUNS / 2, "{a} {b}");
            }
        }
        let mut seen = order();
        assert!(!seen.is_sorted());
        seen.sort_unstable();
        assert!(seen.iter().enumerate().all(|(i, &r)| usize::from(r) == i));
        assert_eq!(CHECKS.iter().filter(|c| **c).count(), CHECKS.len() / 2);
    }

    #[test]
    fn finds_the_settings_that_cost_time_and_leaves_them_on() {
        let mut s = fake();
        let mut test = Test::start(&mut s, Instant::now()).expect("starts");
        assert_eq!(test.factors.len(), CANDIDATES.len());
        let say = play(&mut s, &mut test, |s, i| {
            let mut ms = 45.0 * noise(i);
            if is_lowered(s, "tree_quality") { ms *= 0.93 }
            if is_lowered(s, "vrs_enabled") { ms *= 0.96 }
            if is_lowered(s, "decal_quality") { ms *= 1.05 }
            ms
        });
        let Say::Lines(lines) = say else { panic!("{say:?}") };
        assert!(lines[0].starts_with("Faster settings on: "), "{lines:?}");
        let on: Vec<&str> = test.winners.iter().map(|&f| s.opts[test.factors[f].0].def.key).collect();
        assert!(on.contains(&"tree_quality") && on.contains(&"vrs_enabled") && !on.contains(&"decal_quality"), "{on:?}");
        // F12 goes back to the player's own, and to the faster ones again.
        let now = test.since;
        test.pressed(&mut s, now);
        assert!(s.opts.iter().all(|o| o.queued.unwrap_or(o.running) == o.wanted));
        test.pressed(&mut s, now);
        assert_eq!(s.opts.iter().filter(|o| o.queued.unwrap_or(o.running).is_some()).count(), on.len());
    }

    #[test]
    fn nothing_to_gain_or_a_stop_puts_the_players_own_back() {
        let mut s = fake();
        let own = s.opts.iter().position(|o| o.def.key == "grass_lod").expect("there");
        s.opts[own].wanted = s.opts[own].def.choices.iter().position(|c| c.text == "2");
        s.opts[own].running = s.opts[own].wanted;
        let back = |s: &State| s.opts.iter().all(|o| o.queued.unwrap_or(o.running) == o.wanted);
        let mut test = Test::start(&mut s, Instant::now()).expect("starts");
        assert!(!back(&s));
        play(&mut s, &mut test, |s, _| if is_lowered(s, "tree_quality") { 46.0 } else { 45.0 });
        assert!(test.winners.is_empty() && back(&s));
        let mut test = Test::start(&mut s, Instant::now()).expect("starts");
        let now = test.since;
        test.pressed(&mut s, now);
        assert!(!test.running() && back(&s));
        // A title that hands no frames over does not hold the test for ever.
        let mut test = Test::start(&mut s, Instant::now()).expect("starts");
        play(&mut s, &mut test, |_, _| 1000.0);
        assert!(back(&s));
    }

    #[test]
    fn a_change_the_title_does_not_take_ends_the_test() {
        let mut s = fake();
        let mut test = Test::start(&mut s, Instant::now()).expect("starts");
        let mut now = test.since;
        while test.running() {
            now += Duration::from_millis(40);
            test.frame(&mut s, now, || [0; 3]);
        }
        assert!(now - test.since < Duration::from_secs(1) && test.winners.is_empty());
        assert!(s.opts.iter().all(|o| o.queued.unwrap_or(o.running) == o.wanted));
    }

    #[test]
    fn a_setting_already_at_its_cheaper_value_is_left_out() {
        let mut s = fake();
        for o in &mut s.opts {
            if o.def.key == "tree_quality" { o.title = Some(0.0) }
            if o.def.key == "small_cull_threshold" { o.title = Some(4.0) }
            if o.def.key == "pom_quality" { o.env = Some(("low".to_owned(), 0.0)) }
        }
        let test = Test::start(&mut s, Instant::now()).expect("starts");
        assert_eq!(test.factors.len(), CANDIDATES.len() - 3);
        s.applied = false;
        assert!(Test::start(&mut s, Instant::now()).is_none());
    }
}
