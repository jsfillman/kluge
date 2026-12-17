use kluge_check::{lex, match_phrase, place, resolve, JobOrder, Match, PoolOffer, QueueConfig, Window};

#[test]
fn project_parses_and_p_is_its_letter() {
    assert_eq!(match_phrase("p"), Match::One("project"));
    assert_eq!(match_phrase("project"), Match::One("project"));
    let spec = resolve(
        &[],
        &lex("run train.py\nproject atlas\nteam kernel-search\n").unwrap(),
        &[],
    )
    .unwrap();
    assert_eq!(spec.project.as_deref(), Some("atlas"));
    assert_eq!(spec.team.as_deref(), Some("kernel-search"));
}

#[test]
fn a_window_bumps_only_while_it_is_open_for_a_listed_claim() {
    let window = Window {
        name: "atlas-week".to_string(),
        expiry: 100,
        now: 50,
        projects: vec!["atlas".to_string(), "beta".to_string()],
        people: vec!["ada".to_string()],
    };
    assert_eq!(window.projects, ["atlas", "beta"]);
    let hit = window.claim(Some("atlas"), Some("ada"));
    assert!(hit.bump);
    assert!(hit.message.is_empty());
    let expired = Window { now: 100, ..window.clone() };
    let missed = expired.claim(Some("atlas"), Some("ada"));
    assert!(!missed.bump);
    assert!(missed.message.contains("did not apply"), "{}", missed.message);
    let other = window.claim(Some("q"), Some("ada"));
    assert!(!other.bump);
    assert!(other.message.contains("did not apply"), "{}", other.message);
    let stranger = window.claim(Some("atlas"), Some("bea"));
    assert!(!stranger.bump);
    let pool = PoolOffer { gpus: 10 };
    let config = QueueConfig {
        small_gpu_hours: None,
        reserve_fraction: None,
        age_cap_minutes: 60,
    };
    let plan = place(
        &[JobOrder {
            name: "short".to_string(),
            on: 1,
            across: 1,
            for_hours: 0.1,
            waited_minutes: 0,
            running: false,
            priority: 0,
        }],
        &pool,
        &config,
    );
    assert_eq!(plan.reserve_gpus, 2);
    assert!(hit.bump);
}
