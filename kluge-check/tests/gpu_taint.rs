//! E28-T1: a cloud puts `nvidia.com/gpu:NoSchedule` on its GPU nodes.
use kluge_check::{lex, nodes_from, render_run, resolve, NodeFact, Site};

fn yaml(across: u32) -> String {
    let text = format!("run t\non 1 sim\nacross {across}\nfor 1h\nuse busybox:1\nname t\ndir /r\n");
    let spec = resolve(&[], &lex(&text).unwrap(), &[]).unwrap();
    render_run(&spec, 7, "kluge", 0, &Site { root: Some("/r".to_string()), ..Site::default() })
}

const GPU: &str = "- key: nvidia.com/gpu\n";

#[test]
fn every_pod_tolerates_the_gpu_taint() {
    for across in [1, 2] {
        let yaml = yaml(across);
        let at = yaml.find(GPU).unwrap_or_else(|| panic!("{yaml}"));
        let toleration: Vec<&str> = yaml[at..].lines().skip(1).take(2).map(str::trim).collect();
        assert_eq!(toleration, ["operator: Exists", "effect: NoSchedule"], "{yaml}");
        assert_eq!(yaml.matches(GPU).count(), 1);
    }
}

fn node(taints: &str) -> String {
    format!(
        r#"{{"items":[{{"metadata":{{"name":"n","labels":{{"kluge.dev/gpu":"sim"}}}},
        "spec":{{"taints":[{{"key":"kluge.dev/pool","value":"reserved","effect":"NoSchedule"}}{taints}]}},
        "status":{{"allocatable":{{"nvidia.com/gpu":"1"}}}}}}]}}"#
    )
}

#[test]
fn the_gpu_taint_leaves_the_node_healthy() {
    let healthy = |taints: &str| -> bool {
        let facts: Vec<NodeFact> = nodes_from(&node(taints), r#"{"items":[]}"#).unwrap();
        facts[0].healthy
    };
    assert!(healthy(r#",{"key":"nvidia.com/gpu","effect":"NoSchedule"}"#));
    assert!(healthy(r#",{"key":"nvidia.com/gpu","value":"present","effect":"NoSchedule"}"#));
    // Anything else still means the node cannot take a run now.
    assert!(!healthy(r#",{"key":"nvidia.com/gpu","effect":"NoExecute"}"#));
    assert!(!healthy(r#",{"key":"readiness.k8s.io/gpu-driver","effect":"NoSchedule"}"#));
}
