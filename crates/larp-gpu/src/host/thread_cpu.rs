//! Sample thread CPU at the existing five-second reporting interval. Frame
//! hooks only identify the calling thread, including when Reflex is off.
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
use windows_sys::Win32::System::Threading::{
    GetProcessIdOfThread, GetThreadTimes, OpenThread, THREAD_QUERY_LIMITED_INFORMATION,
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

pub(crate) fn worker_started(index: usize) {
    if let Some(worker) = WORKERS.get(index) {
        worker.note();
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
