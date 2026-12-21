#[test]
#[ignore = "scheduler benchmark; run alone in release mode with --nocapture"]
fn benchmark_submit_capacity_with_real_commands() {
    use std::hint::black_box;
    use std::time::Instant;
    for (batch, rounds) in [(1usize, 2000usize), (64, 2000), (4095, 300)] {
        let scheduler = Scheduler {
            lanes: Mutex::new(test_lanes(32 << 20)),
            work: Condvar::new(),
            finished: Condvar::new(),
        };
        scheduler.lock().lanes.insert(1, Lane::new(0, 4160));
        let mut growth = 0usize;
        let mut submit_ns = Vec::with_capacity(rounds);
        let mut held_ns = Vec::with_capacity(rounds);
        let mut retained = 0;
        for round in 0..rounds + 10 {
            for n in 0..batch {
                let mut lanes = scheduler.lock();
                let lane = lanes.lanes.get_mut(&1).unwrap();
                let capacity = lane.unsubmitted.capacity();
                let mut request = test_req(64 << 10, 0);
                request.tag = black_box((round * batch + n) as u64);
                lane.unsubmitted.push(Command::Read(request, None, StreamKind::Title));
                if round >= 10 && lane.unsubmitted.capacity() != capacity {
                    growth += 1;
                }
            }
            let mut lanes = scheduler.lock();
            let held = Instant::now();
            let begin = Instant::now();
            lanes.submit(1);
            let submit = begin.elapsed().as_nanos();
            let lane = &lanes.lanes[&1];
            retained = lane.unsubmitted.capacity();
            assert_eq!(lane.reads.len(), batch);
            let duration = held.elapsed().as_nanos();
            drop(lanes);
            scheduler.lock().lanes.get_mut(&1).unwrap().reads.clear();
            if round >= 10 {
                submit_ns.push(submit);
                held_ns.push(duration);
            }
        }
        submit_ns.sort_unstable();
        held_ns.sort_unstable();
        println!("submit_capacity batch={batch} rounds={rounds} command_bytes={} retained_commands={retained} retained_bytes={} vector_growth_events={growth} submit_p50_ns={} submit_p99_ns={} mutex_hold_p50_ns={} mutex_hold_p99_ns={}",
            size_of::<Command>(), retained * size_of::<Command>(), submit_ns[rounds / 2], submit_ns[rounds * 99 / 100], held_ns[rounds / 2], held_ns[rounds * 99 / 100]);
    }
}

// Replay six workers completing one read each per round. Count work ahead
// of the marker, independent of the machine's clock and disk. A previous
// large read leaves the title lane ahead in the byte-weighted rotation.
fn polled_burst(reads: usize, lead: u64, age_ms: u64, poll: bool) -> (usize, usize) {
    polled_burst_sized(reads, lead, age_ms, poll, 32 << 10)
}

fn polled_burst_sized(reads: usize, lead: u64, age_ms: u64, poll: bool, size: u32) -> (usize, usize) {
    let array = status_array_for_test(1);
    let mut lanes = test_lanes(64 << 20);
    let mut bulk = Lane::new(0, 512);
    for _ in 0..384 {
        bulk.unsubmitted.push(Command::Read(test_req(16 << 10, 0), None, StreamKind::Texture));
    }
    lanes.lanes.insert(1, bulk);
    lanes.submit(1);
    let mut title = Lane::new(0, 512);
    title.clock = lead;
    for _ in 0..reads {
        title.unsubmitted.push(Command::Read(test_req(size, 0), None, StreamKind::Title));
    }
    title.unsubmitted.push(test_status(array, 0));
    lanes.lanes.insert(2, title);
    lanes.submit(2);
    for read in &mut lanes.lanes.get_mut(&2).unwrap().reads {
        read.2 = Stamp::aged(age_ms);
    }
    if poll { assert!(!is_complete(array, 0)); }
    // SAFETY: the test holds its reference to the array through the
    // replay. Inspect completion without turning an unpolled case into a poll.
    let marker = &unsafe { &*array }.state.entries[0];
    let mut rounds = 0;
    let mut completed = None;
    let mut textures = 0;
    let mut texture_sum = 0;
    loop {
        let group: Vec<_> = (0..6).filter_map(|_| lanes.start()).collect();
        if group.is_empty() { break; }
        rounds += 1;
        for job in group.iter().rev() {
            if job.kind == StreamKind::Texture {
                textures += 1;
                texture_sum += rounds;
            }
            lanes.finish(job, Ok(()));
        }
        if completed.is_none() && marker.result.load(Ordering::Acquire) == S_OK {
            completed = Some(rounds);
        }
    }
    assert_eq!(textures, 384);
    assert_eq!(lanes.staged, 0);
    assert_eq!(rounds, (384 + reads).div_ceil(6));
    release(array);
    (completed.unwrap(), texture_sum)
}

#[test]
#[ignore = "deterministic six-worker scheduler comparison"]
fn benchmark_loren_polled_bursts() {
    for lead in [0, 512 << 10, 2 << 20] {
        for count in [4, 8, 16, 32, 64, 128] {
            let (rounds, textures) = polled_burst(count, lead, 100, true);
            println!("lead_kib={} reads={count} marker_round={rounds} mean_texture_round={:.3}",
                lead >> 10, textures as f64 / 384.);
        }
    }
}

#[test]
fn loren_delayed_polled_work_catches_up_without_stalling_bulk() {
    let (marker, textures) = polled_burst(16, 2 << 20, 100, true);
    // One of each four starts can take the delayed lane. With six
    // workers this finishes 16 reads in the first 11 rounds.
    assert_eq!(marker, 11);
    let (unpolled, bulk) = polled_burst(16, 2 << 20, 100, false);
    assert_eq!(unpolled, 29);
    assert!(textures * 100 < bulk * 103);
    // The first read in this batch is outside the eligible tail.
    assert_eq!(polled_burst(33, 2 << 20, 100, true).0, 38);
}

#[test]
fn loren_burst_only_helps_older_polled_dependencies() {
    // Same byte clocks, lengths and workers. A 100 ms gap uses the
    // original weighted path. A 250 ms gap qualifies for catch-up.
    let (normal, bulk) = polled_burst(48, 8 << 20, 100, true);
    let (earlier, textures) = polled_burst(48, 8 << 20, 250, true);
    println!("marker rounds {normal} -> {earlier}, mean texture round {:.2} -> {:.2}",
        bulk as f64 / 384., textures as f64 / 384.);
    // 16 early reads spaced 13 starts apart, then the existing
    // 1-in-4 tail. The last read starts at 16*13 + 31*4 + 1.
    assert_eq!((normal, earlier), (72, 56));
    assert!(textures * 100 < bulk * 113);
    assert_eq!(polled_burst(48, 8 << 20, 250, false), (normal, bulk));
    assert_eq!(polled_burst(49, 8 << 20, 250, true).0, 73);
}

#[test]
fn loren_small_polled_reads_improve_completion_with_bounded_texture_cost() {
    for count in BURST_TAIL + 1..=SMALL_TAIL {
        let (normal, bulk) = polled_burst_sized(count, 8 << 20, 250, false, 8192);
        let (early, textures) = polled_burst_sized(count, 8 << 20, 250, true, 8192);
        println!("reads={count} marker rounds {normal} -> {early}, mean texture round {:.2} -> {:.2}",
            bulk as f64 / 384., textures as f64 / 384.);
        assert!(early < normal);
        assert!(textures * 100 < bulk * 113);
        assert_eq!(polled_burst_sized(count, 8 << 20, 250, true, 8193).0, normal);
    }
}
