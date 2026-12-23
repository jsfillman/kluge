//! E22-T4: nothing waiting is `0.000`, not `-0.000`.
#[test]
fn nothing_waiting_is_a_plain_zero() {
    let report = kluge_check::load_report(&kluge_check::LoadSnapshot {
        pool_gpus: 8,
        caller: "me".to_string(),
        age_cap_minutes: 60,
        jobs: Vec::new(),
    });
    assert!(report.mine_waiting_gpu_hours.is_sign_positive());
    let text = kluge_check::format_load(&report);
    assert!(!text.contains("-0"), "{text}");
}
