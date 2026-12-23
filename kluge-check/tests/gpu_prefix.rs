use kluge_check::{check_pool, lex, resolve, resolve_gpu_prefix, Code, GpuShape, NodeFact};

fn kinds(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_string()).collect()
}

fn shape(count: u32, kind: &str) -> GpuShape {
    GpuShape {
        count,
        kind: kind.to_string(),
    }
}

#[test]
fn unique_prefix_becomes_the_pool_kind() {
    let only = kinds(&["h100"]);
    let eight = resolve_gpu_prefix(&shape(8, "h"), &only).unwrap();
    assert_eq!(eight, shape(8, "h100"));
    let one = resolve_gpu_prefix(&shape(1, "h"), &only).unwrap();
    assert_eq!(one, shape(1, "h100"));
}

#[test]
fn shared_prefix_lists_both_and_does_not_rewrite() {
    let err = resolve_gpu_prefix(&shape(8, "h"), &kinds(&["h100", "h200"])).unwrap_err();
    assert_eq!(err.code, Code::ParseAmbiguous);
    assert!(err.message.contains("h100") && err.message.contains("h200"), "{err:?}");
}

#[test]
fn unknown_kind_is_pool_type() {
    let err = resolve_gpu_prefix(&shape(1, "z"), &kinds(&["h100"])).unwrap_err();
    assert_eq!(err.code, Code::PoolType);
}

#[test]
fn pool_check_resolves_before_the_shape() {
    let spec = resolve(&[], &lex("run t\non 8 h\nfor 1h\n").unwrap(), &[]).unwrap();
    let nodes: Vec<NodeFact> = (0..4)
        .map(|_| NodeFact {
            kind: "h100".to_string(),
            gpus: 8,
            healthy: true,
            free: true,
        })
        .collect();
    let diagnostics = check_pool(&spec, &nodes, 64);
    assert!(
        diagnostics.iter().all(|item| item.code != Code::PoolType),
        "{diagnostics:?}"
    );
    assert!(
        diagnostics
            .iter()
            .all(|item| item.severity != kluge_check::Severity::Error),
        "{diagnostics:?}"
    );
}
