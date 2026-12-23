use kluge_check::{load_page, load_report, LoadJob, LoadSnapshot};

#[test]
fn the_page_shows_the_same_numbers_and_has_no_controls() {
    let report = load_report(&LoadSnapshot {
        pool_gpus: 10,
        caller: "ada".to_string(),
        age_cap_minutes: 60,
        jobs: vec![
            LoadJob {
                name: "big".to_string(),
                owner: "ada".to_string(),
                on: 8,
                across: 1,
                for_hours: 336.0,
                elapsed_hours: 0.0,
                running: false,
                waited_minutes: 120,
            },
            LoadJob {
                name: "short-0".to_string(),
                owner: "ada".to_string(),
                on: 1,
                across: 1,
                for_hours: 5.0 / 60.0,
                elapsed_hours: 0.0,
                running: false,
                waited_minutes: 0,
            },
        ],
    });
    let html = load_page(&report);
    assert!(html.contains("busy 0"), "{html}");
    assert!(html.contains("held 8"), "{html}");
    assert!(html.contains("short-0"), "{html}");
    assert!(html.contains("big"), "{html}");
    assert!(!html.contains("<button"), "{html}");
    assert!(!html.contains("<form"), "{html}");
    assert!(!html.contains("submit"), "{html}");
    assert!(!html.contains("cancel"), "{html}");
}
