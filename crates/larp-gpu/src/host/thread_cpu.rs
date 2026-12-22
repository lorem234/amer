//! Sample thread CPU at the existing five-second reporting interval. Frame
//! hooks only identify the calling thread, including when Reflex is off.
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::collections::HashMap;
use std::sync::{OnceLock, mpsc};
use std::time::Instant;
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessorNumber, GetCurrentThread, GetProcessIdOfThread, GetThreadTimes,
    OpenThread, SetThreadIdealProcessor, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
    THREAD_QUERY_LIMITED_INFORMATION,
};

pub(crate) struct Role(AtomicU32);

impl Role {
    const EMPTY: Self = Self(AtomicU32::new(0));

    pub(crate) fn note(&self) {
        self.0.store(super::thread_id(), Relaxed);
    }
}

pub(crate) static SIMULATION: Role = Role::EMPTY;
pub(crate) static RENDER: Role = Role::EMPTY;
pub(crate) static SUBMIT: Role = Role::EMPTY;
static WORKERS: [Role; 32] = [const { Role::EMPTY }; 32];

struct CorePlan {
    preferred: Vec<u32>,
    fast: u64,
}

fn core_plan(mut cores: Vec<(u8, u64)>, allowed: u64) -> Option<CorePlan> {
    for (_, mask) in &mut cores {
        *mask &= allowed;
    }
    cores.retain(|&(_, mask)| mask != 0);
    cores.sort_by_key(|&(class, _)| std::cmp::Reverse(class));
    let fastest = cores.first()?.0;
    if fastest == cores.last()?.0 {
        return None;
    }
    let mut used = 0;
    let mut fast = 0;
    let mut preferred = Vec::new();
    for (class, mask) in cores {
        if mask & used != 0 {
            return None;
        }
        used |= mask;
        if class == fastest {
            fast |= mask;
        }
        // Only one logical processor per physical core, even with SMT.
        preferred.push(mask.trailing_zeros());
    }
    Some(CorePlan { preferred, fast })
}

static PLAN: OnceLock<CorePlan> = OnceLock::new();

/// Single-group Windows topology (efficiency class, processor mask).
/// Ideal processors are preferences only. Never change thread affinity.
pub fn suggest_translation_cores(cores: Vec<(u8, u64)>, allowed: u64) {
    if let Some(plan) = core_plan(cores, allowed) {
        tracing::info!(order = ?plan.preferred, fast_mask = plan.fast, allowed, "translation worker preferences");
        let _ = PLAN.set(plan);
    } else {
        tracing::info!("translation workers: no distinct core classes, using Windows defaults");
    }
}

/// `LARP_LIST_PRIORITY=normal` leaves the translation workers at the normal
/// priority. Anything else raises them.
fn raises_workers(value: Option<&str>) -> bool {
    !value.is_some_and(|v| v.trim().eq_ignore_ascii_case("normal"))
}

/// The title's job threads run two steps above normal and fill a 6C/12T host
/// in bursts. Workers at the normal priority queued behind them for about
/// half their working time while the title's submission waited for the lists.
/// Level with those threads, that wait fell from 15.4 to 3.0 ms a frame and
/// the 95th percentile between presents from about 72 to 58 ms (115 windows,
/// priorities alternated every 30 s in one session). Median FPS did not rise.
/// Audio threads stay level or above.
fn raise_worker(index: usize) {
    let value = std::env::var("LARP_LIST_PRIORITY").ok();
    if !raises_workers(value.as_deref()) {
        return;
    }
    // SAFETY: the pseudo-handle refers to this worker.
    if unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) } == 0 {
        tracing::warn!(index, "translation worker priority declined");
    } else if index == 0 {
        tracing::info!("translation workers: raised to the title's job priority (LARP_LIST_PRIORITY=normal: not)");
    }
}

pub(crate) fn worker_started(index: usize) {
    raise_worker(index);
    if let Some(worker) = WORKERS.get(index) {
        worker.note();
    }
    if let Some(&cpu) = PLAN.get().and_then(|plan| plan.preferred.get(index)) {
        // SAFETY: the pseudo-handle refers to this worker. The CPU comes
        // from the group-zero process mask and is less than 64.
        if unsafe { SetThreadIdealProcessor(GetCurrentThread(), cpu) } == u32::MAX {
            tracing::warn!(index, cpu, "translation worker preference declined");
        }
    }
}

#[repr(align(64))]
struct Placement {
    fast: AtomicU32,
    other: AtomicU32,
}
static SAMPLES: [Placement; 32] = [const {
    Placement { fast: AtomicU32::new(0), other: AtomicU32::new(0) }
}; 32];

// One sample when taking a recording, never per command or draw.
pub(crate) fn sample_worker(index: usize) {
    if let (Some(plan), Some(s)) = (PLAN.get(), SAMPLES.get(index)) {
        // SAFETY: queries the calling thread and takes no pointers.
        let cpu = unsafe { GetCurrentProcessorNumber() };
        let counter = if cpu < 64 && plan.fast & (1u64 << cpu) != 0 { &s.fast } else { &s.other };
        counter.fetch_add(1, Relaxed);
    }
}

#[derive(Clone, Copy)]
struct Sample {
    id: u32,
    created: u64,
    ticks: u64,
}

fn read(id: u32) -> Option<Sample> {
    if id == 0 {
        return None;
    }
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: Query only this process's threads, with separate output times.
    // Close the limited-query handle on both success and failure.
    let ok = unsafe {
        let handle = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, id);
        if handle.is_null() {
            return None;
        }
        let ok = GetProcessIdOfThread(handle) == std::process::id()
            && GetThreadTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) != 0;
        CloseHandle(handle);
        ok
    };
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    ok.then(|| Sample { id, created: ticks(created), ticks: ticks(kernel) + ticks(user) })
}

fn percent(old: Sample, new: Sample, seconds: f64) -> Option<f64> {
    // Never charge time from a previous thread, even if Windows reused its ID.
    if old.id != new.id || old.created != new.created || seconds <= 0.0 {
        return None;
    }
    Some(new.ticks.checked_sub(old.ticks)? as f64 / (100_000.0 * seconds))
}

#[derive(Default)]
pub(super) struct Sampler {
    main: [Option<Sample>; 3],
    workers: [Option<Sample>; 32],
}

impl Sampler {
    pub(super) fn report(&mut self, seconds: f64) {
        if PLAN.get().is_some() {
            let counts: Vec<_> = SAMPLES.iter().enumerate().filter_map(|(i, s)| {
                let fast = s.fast.swap(0, Relaxed);
                let other = s.other.swap(0, Relaxed);
                (fast != 0 || other != 0).then(|| format!("list-{i}={fast}/{other}"))
            }).collect();
            if !counts.is_empty() {
                tracing::info!("translation placement (fast/other recording starts): {}", counts.join(" "));
            }
        }
        let mut entries = Vec::new();
        let mut add = |name: &str, role: &Role, previous: &mut Option<Sample>| {
            let next = read(role.0.load(Relaxed));
            if let (Some(old), Some(new)) = (*previous, next)
                && let Some(cpu) = percent(old, new, seconds)
            {
                entries.push(format!("{name}[{}]={cpu:.1}%", new.id));
            }
            *previous = next;
        };
        for ((name, role), slot) in [("simulation", &SIMULATION), ("render", &RENDER), ("submit", &SUBMIT)]
            .into_iter().zip(&mut self.main)
        {
            add(name, role, slot);
        }
        for (i, (role, slot)) in WORKERS.iter().zip(&mut self.workers).enumerate() {
            if role.0.load(Relaxed) != 0 {
                add(&format!("list-{i}"), role, slot);
            }
        }
        if !entries.is_empty() {
            tracing::info!("thread CPU (100% = one logical processor): {}", entries.join(" "));
        }
    }
}

fn snapshot() -> Option<HashMap<u32, Sample>> {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    let mut threads = HashMap::new();
    let pid = std::process::id();
    // SAFETY: sized entry and a private snapshot, released after enumeration.
    // Filter by PID before opening any thread. read checks ownership again.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut entry: THREADENTRY32 = std::mem::zeroed();
        entry.dwSize = size_of::<THREADENTRY32>() as u32;
        let mut more = Thread32First(snapshot, &mut entry) != 0;
        while more {
            if entry.th32OwnerProcessID == pid && let Some(s) = read(entry.th32ThreadID) {
                threads.insert(s.id, s);
            }
            entry.dwSize = size_of::<THREADENTRY32>() as u32;
            more = Thread32Next(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    Some(threads)
}

fn ranked(old: &HashMap<u32, Sample>, new: &HashMap<u32, Sample>, seconds: f64) -> Vec<(u32, f64)> {
    let mut top: Vec<_> = new.values().filter_map(|&s| {
        let cpu = percent(*old.get(&s.id)?, s, seconds)?;
        (cpu > 0.0).then_some((s.id, cpu))
    }).collect();
    top.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    top
}

// The frame meter only sends a nonblocking tick. Never queue snapshots if
// the background sampler falls behind. Use actual time between snapshots.
pub(super) fn sample_process() {
    static TICK: OnceLock<Option<mpsc::SyncSender<()>>> = OnceLock::new();
    let tx = TICK.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel(1);
        let worker = std::thread::Builder::new().name("Loren CPU sampler".into()).spawn(move || {
            super::background_thread();
            let mut last = None;
            while rx.recv().is_ok() {
                let Some(current) = snapshot() else {
                    tracing::warn!("Loren CPU sampler could not enumerate process threads");
                    continue;
                };
                let now = Instant::now();
                if let Some((then, old)) = last.take() {
                    let seconds = now.duration_since(then).as_secs_f64();
                    let top = ranked(&old, &current, seconds);
                    let names: Vec<_> = top.iter().take(12).map(|&(id, cpu)| {
                        let name: String = crate::stall::name_of(id).chars()
                            .filter(|c| !c.is_control()).take(48).collect();
                        let name = if name.is_empty() { "unnamed" } else { &name };
                        format!("{name}[{id}]={cpu:.1}%")
                    }).collect();
                    tracing::info!(sampled = current.len(), active = top.len(),
                        "top thread CPU over {seconds:.2}s (100% = one logical processor): {}", names.join(" "));
                }
                last = Some((now, current));
            }
        });
        if let Err(e) = worker {
            tracing::warn!(error = %e, "Loren CPU sampler unavailable");
            return None;
        }
        Some(tx)
    });
    if let Some(tx) = tx {
        let _ = tx.try_send(());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_obey_process_mask_and_avoid_smt_siblings() {
        let cores = vec![(0, 256), (1, 3), (1, 12), (1, 48), (1, 192), (0, 512), (0, 1024), (0, 2048)];
        let plan = core_plan(cores.clone(), 4095).unwrap();
        assert_eq!(&plan.preferred[..6], &[0, 2, 4, 6, 8, 9]);
        assert_eq!(plan.fast, 255);
        let limited = core_plan(cores.clone(), 2 | 512).unwrap();
        assert_eq!(limited.preferred, [1, 9]);
        assert_eq!(limited.fast, 2);
        assert!(core_plan(cores, 255).is_none());
        assert!(core_plan(vec![], 0).is_none());
        assert!(core_plan(vec![(0, 1), (1, 3)], 3).is_none());
    }

    #[test]
    fn loren_workers_are_raised_unless_set_to_normal() {
        assert!(raises_workers(None));
        assert!(raises_workers(Some("")));
        assert!(raises_workers(Some("raised")));
        assert!(!raises_workers(Some(" Normal ")));
    }

    #[test]
    fn loren_raising_a_worker_changes_only_its_own_thread() {
        use windows_sys::Win32::System::Threading::GetThreadPriority;
        // SAFETY: the pseudo-handle refers to the calling thread.
        let own = || unsafe { GetThreadPriority(GetCurrentThread()) };
        let before = own();
        let worker = std::thread::spawn(move || {
            raise_worker(1);
            own()
        });
        let raised = raises_workers(std::env::var("LARP_LIST_PRIORITY").ok().as_deref());
        assert_eq!(worker.join().unwrap(), if raised { THREAD_PRIORITY_HIGHEST } else { 0 });
        assert_eq!(own(), before);
    }

    #[test]
    fn measures_cpu_time_only_across_matching_samples() {
        let a = Sample { id: 1, created: 2, ticks: 10 };
        let b = Sample { ticks: 25_000_010, ..a };
        assert_eq!(percent(a, b, 5.0), Some(50.0));
        assert_eq!(percent(a, Sample { created: 3, ..b }, 5.0), None);
        assert_eq!(percent(a, Sample { id: 2, ..b }, 5.0), None);
        assert_eq!(percent(b, a, 5.0), None);
        assert_eq!(percent(a, b, 0.0), None);
    }

    #[test]
    fn reads_the_calling_thread() {
        assert!(read(0).is_none());
        let id = super::super::thread_id();
        assert_eq!(read(id).unwrap().id, id);
    }

    #[test]
    fn enumerates_own_thread_and_ranks_matching_lifetimes() {
        let id = super::super::thread_id();
        assert!(snapshot().unwrap().contains_key(&id));
        let sample = |id, created, ticks| (id, Sample { id, created, ticks });
        let before = HashMap::from([sample(1, 1, 0), sample(2, 1, 0), sample(3, 1, 0)]);
        let after = HashMap::from([
            sample(1, 1, 1_000_000), sample(2, 2, 9_000_000),
            sample(3, 1, 5_000_000), sample(4, 1, 8_000_000),
        ]);
        assert_eq!(ranked(&before, &after, 1.0), [(3, 50.0), (1, 10.0)]);
    }
}
