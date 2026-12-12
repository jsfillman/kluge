use kluge_check::{load_report, LoadJob, LoadSnapshot};
use kluge_cli::main_with;

fn two_weeks() -> LoadSnapshot {
    let mut jobs = vec![LoadJob {
        name: "big".to_string(),
        owner: "ada".to_string(),
        on: 8,
        across: 1,
        for_hours: 14.0 * 24.0,
        elapsed_hours: 0.0,
        running: false,
        waited_minutes: 120,
    }];
    for index in 0..20 {
        jobs.push(LoadJob {
            name: format!("short-{index}"),
            owner: "ada".to_string(),
            on: 1,
            across: 1,
            for_hours: 5.0 / 60.0,
            elapsed_hours: 0.0,
            running: false,
            waited_minutes: 0,
        });
    }
    LoadSnapshot {
        pool_gpus: 10,
        caller: "ada".to_string(),
        age_cap_minutes: 60,
        jobs,
    }
}

#[test]
fn the_snapshot_keeps_short_work_ahead_of_the_two_week_job() {
    let report = load_report(&two_weeks());
    assert_eq!(report.busy, 0);
    assert_eq!(report.held, 8);
    assert_eq!(report.free, 2);
    assert_eq!(report.mine_running, 0);
    let expected = 8.0 * 14.0 * 24.0 + 20.0 * 5.0 / 60.0;
    assert!((report.mine_waiting_gpu_hours - expected).abs() < 0.01);
    let big = report.waits.iter().find(|item| item.name == "big").unwrap();
    let short = report.waits.iter().find(|item| item.name == "short-0").unwrap();
    assert!(short.completion_hours < 1.0, "{}", short.completion_hours);
    assert!(big.completion_hours > 300.0, "{}", big.completion_hours);
    assert!(short.completion_hours < big.completion_hours);
}

#[test]
fn a_running_job_finishes_on_the_remaining_wall() {
    let report = load_report(&LoadSnapshot {
        pool_gpus: 10,
        caller: "ada".to_string(),
        age_cap_minutes: 60,
        jobs: vec![LoadJob {
            name: "train".to_string(),
            owner: "ada".to_string(),
            on: 1,
            across: 1,
            for_hours: 6.0,
            elapsed_hours: 2.0,
            running: true,
            waited_minutes: 0,
        }],
    });
    assert!((report.waits[0].completion_hours - 4.0).abs() < 0.001);
}

#[test]
fn load_prints_the_snapshot_and_is_an_exact_word() {
    let path = std::env::temp_dir().join(format!("kluge-load-{}.json", std::process::id()));
    std::fs::write(
        &path,
        r#"{"poolGpus":10,"caller":"ada","ageCapMinutes":60,"jobs":[{"name":"big","owner":"ada","on":8,"across":1,"forHours":336,"elapsedHours":0,"running":false,"waitedMinutes":120}]}"#,
    )
    .unwrap();
    let (code, out) = main_with(
        &args(&["kluge", "load", "--snapshot", path.to_str().unwrap()]),
        None,
    );
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("busy 0"), "{out}");
    assert!(out.contains("held 8"), "{out}");
    assert!(!out.contains("submit"), "{out}");
    let (code, out) = main_with(&args(&["kluge", "loa"]), None);
    assert_ne!(code, 0, "{out}");
    let _ = std::fs::remove_file(path);
}

fn args(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_string()).collect()
}
