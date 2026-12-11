use kluge_cli::WatchModel;

#[test]
fn q_detaches_without_cancel() {
    let mut model = WatchModel::new(vec!["ablation".to_string()]);
    model.press_q();
    assert!(model.detached);
    assert!(!model.cancelled);
}

#[test]
fn rows_render() {
    let model = WatchModel::new(vec!["ablation".to_string(), "other".to_string()]);
    assert_eq!(model.render(), "ablation\nother");
}

#[test]
fn frame_shows_status_records_and_q_does_not_cancel() {
    let mut model = WatchModel::from_columns(
        &[("ablation", "pending", 8, 12)],
        "waiting for a machine",
    );
    let text = model.render();
    assert!(text.contains("NAME") && text.contains("STATE"), "{text}");
    assert!(text.contains("ablation") && text.contains("pending"), "{text}");
    assert!(text.contains('8') && text.contains("12"), "{text}");
    assert!(text.contains("waiting for a machine"), "{text}");
    model.press_q();
    assert!(model.detached);
    assert!(!model.cancelled);
}
