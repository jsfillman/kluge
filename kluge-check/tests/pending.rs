use kluge_check::{explain_line, pending_reason};

const QUOTA: &str = r#"{"status":{"conditions":[{"type":"Admitted","status":"False","message":"insufficient quota for the team"}]}}"#;
const GANG: &str = r#"{"status":{"conditions":[{"type":"Admitted","status":"False","reason":"PodsReady","message":"the group is not all runnable"}]}}"#;
const ADMITTED: &str = r#"{"status":{"conditions":[{"type":"Admitted","status":"True","message":"admitted"}]}}"#;
const PULL: &str = r#"{"items":[{"status":{"phase":"Pending","containerStatuses":[{"state":{"waiting":{"reason":"ImagePullBackOff"}}}]}}]}"#;
const ERR_PULL: &str = r#"{"items":[{"status":{"phase":"Pending","containerStatuses":[{"state":{"waiting":{"reason":"ErrImagePull"}}}]}}]}"#;
const UNSCHED: &str = r#"{"items":[{"status":{"phase":"Pending","conditions":[{"type":"PodScheduled","status":"False","reason":"Unschedulable","message":"insufficient nvidia.com/gpu"}]}}]}"#;
const EMPTY: &str = r#"{"items":[]}"#;

#[test]
fn quota_names_the_quota() {
    let line = pending_reason(QUOTA, EMPTY).unwrap();
    assert!(line.contains("quota"), "{line}");
    assert!(line.contains("insufficient quota"), "{line}");
}

#[test]
fn gang_waits_for_the_group() {
    let line = pending_reason(GANG, EMPTY).unwrap();
    assert!(line.contains("not all runnable"), "{line}");
}

#[test]
fn image_pull_names_the_waiting_reason() {
    let line = pending_reason(ADMITTED, PULL).unwrap();
    assert!(line.contains("ImagePullBackOff"), "{line}");
    let line = pending_reason(ADMITTED, ERR_PULL).unwrap();
    assert!(line.contains("ErrImagePull"), "{line}");
}

#[test]
fn an_admitted_unschedulable_pod_is_a_full_pool() {
    let line = pending_reason(ADMITTED, UNSCHED).unwrap();
    assert!(line.contains("pool"), "{line}");
}

#[test]
fn explain_uses_the_pending_line_when_the_record_has_none() {
    let line = explain_line("", QUOTA, EMPTY);
    assert!(line.contains("quota"), "{line}");
    let kept = explain_line("waiting for a machine", QUOTA, EMPTY);
    assert_eq!(kept, "waiting for a machine");
}
