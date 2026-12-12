use kluge_check::{
    chunk_digest, gesture, gesture_out, place, serve_chunks, serve_objects, CacheClient, JobOrder,
    ObjectClient, Placement, PoolOffer, QueueConfig,
};

#[test]
fn a_drop_writes_one_cache_file_or_one_object_and_a_drag_fetches_one_key() {
    let cache = CacheClient::new(&serve_chunks());
    let objects = ObjectClient::new(&serve_objects());
    let root = "/scratch/team";
    let source = b"fn main() {}";
    gesture(
        source,
        "/scratch/team/work/main.py",
        Placement::Cache,
        root,
        &cache,
        &objects,
    )
    .unwrap();
    let files = cache.list_files("/scratch/team/work/").unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].digest, chunk_digest(source));
    assert_eq!(cache.get_chunk(&chunk_digest(source)).unwrap(), source);

    objects.put_object("/scratch/team/other.bin", b"leave-me").unwrap();
    let output = b"tensor";
    gesture(
        output,
        "/scratch/team/work/out/a.pt",
        Placement::Object,
        root,
        &cache,
        &objects,
    )
    .unwrap();
    assert_eq!(objects.get_object("/scratch/team/work/out/a.pt").unwrap(), output);
    let listed = objects.list_objects("/scratch/team/").unwrap();
    assert_eq!(listed.len(), 2);

    let local = std::env::temp_dir().join(format!("kluge-drag-{}", std::process::id()));
    let _ = std::fs::remove_file(&local);
    gesture_out("/scratch/team/work/out/a.pt", &local, &objects).unwrap();
    assert_eq!(std::fs::read(&local).unwrap(), output);
    assert!(gesture(b"nope", "/tmp/nope", Placement::Cache, root, &cache, &objects).is_err());
    let _ = std::fs::remove_file(local);
}

fn job(name: &str, on: u32, hours: f64, waited: u64, running: bool) -> JobOrder {
    JobOrder {
        name: name.to_string(),
        on,
        across: 1,
        for_hours: hours,
        waited_minutes: waited,
        running,
        priority: if running { 1000 } else { 0 },
    }
}

fn config(cap: u64) -> QueueConfig {
    QueueConfig {
        small_gpu_hours: None,
        reserve_fraction: None,
        age_cap_minutes: cap,
    }
}

#[test]
fn a_huge_job_does_not_park_short_work_or_take_the_reserve() {
    let pool = PoolOffer { gpus: 10 };
    let two_weeks = 14.0 * 24.0;
    let mut waiting = vec![job("big", 8, two_weeks, 10, false)];
    for index in 0..20 {
        waiting.push(job(&format!("short-{index}"), 1, 5.0 / 60.0, 0, false));
    }
    let plan = place(&waiting, &pool, &config(60));
    assert_eq!(plan.reserve_gpus, 2);
    let big = plan.jobs.iter().find(|item| item.name == "big").unwrap();
    assert_eq!(big.queue, "kluge");
    assert!(!big.held);
    assert_eq!(big.priority, 10);
    assert!(plan
        .jobs
        .iter()
        .filter(|item| item.name.starts_with("short-"))
        .all(|item| item.queue == "kluge-small"));
}

#[test]
fn past_the_cap_the_gap_is_held_and_new_short_jobs_do_not_reset_it() {
    let pool = PoolOffer { gpus: 10 };
    let two_weeks = 14.0 * 24.0;
    let mut waiting = vec![job("big", 8, two_weeks, 120, false)];
    for index in 0..20 {
        waiting.push(job(&format!("short-{index}"), 1, 5.0 / 60.0, 0, false));
    }
    let plan = place(&waiting, &pool, &config(60));
    let big = plan.jobs.iter().find(|item| item.name == "big").unwrap();
    assert!(big.held);
    assert_eq!(big.priority, 60);
    assert_eq!(big.queue, "kluge");
    assert!(plan
        .jobs
        .iter()
        .filter(|item| item.name.starts_with("short-"))
        .all(|item| item.queue == "kluge-small"));
}

#[test]
fn a_running_job_keeps_its_priority() {
    let pool = PoolOffer { gpus: 10 };
    let waiting = vec![
        job("running", 8, 1.0, 5, true),
        job("short", 1, 0.1, 0, false),
    ];
    let plan = place(&waiting, &pool, &config(60));
    let running = plan.jobs.iter().find(|item| item.name == "running").unwrap();
    let short = plan.jobs.iter().find(|item| item.name == "short").unwrap();
    assert_eq!(running.priority, 1000);
    assert!(short.priority < running.priority);
}

#[test]
fn short_work_uses_the_main_slice_when_no_large_job_is_waiting() {
    let pool = PoolOffer { gpus: 10 };
    let plan = place(&[job("short", 1, 0.1, 0, false)], &pool, &config(60));
    assert_eq!(plan.jobs[0].queue, "kluge");
}
