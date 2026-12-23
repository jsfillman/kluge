use std::process::Command;

fn render(extra: &[&str]) -> String {
    let chart = concat!(env!("CARGO_MANIFEST_DIR"), "/../deploy/kluge");
    let mut args = vec!["template", "kluge", chart];
    args.extend_from_slice(extra);
    let out = Command::new("helm").args(&args).output().expect("helm on PATH");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn the_controller_pod_has_a_proxy_and_its_address() {
    let yaml = render(&[]);
    assert!(yaml.contains("- name: apiserver-proxy"), "{yaml}");
    assert!(yaml.contains("--address=127.0.0.1"), "{yaml}");
    assert!(yaml.contains("--port=8001"), "{yaml}");
    assert!(yaml.contains("name: KLUGE_APISERVER\n              value: \"127.0.0.1:8001\""), "{yaml}");
}

#[test]
fn the_chart_passes_the_allow_list_and_the_teams() {
    let yaml = render(&[
        "--set",
        "image.allow={registry.example.com/,busybox}",
        "--set",
        "team.names={kernel-search}",
    ]);
    assert!(yaml.contains("name: KLUGE_IMAGE_ALLOW\n              value: \"registry.example.com/,busybox\""), "{yaml}");
    assert!(yaml.contains("name: KLUGE_TEAMS\n              value: \"kernel-search\""), "{yaml}");
}

#[test]
fn the_service_account_may_do_what_the_spec_lists() {
    let yaml = render(&[]);
    assert!(yaml.contains("kind: ClusterRole\n"), "{yaml}");
    assert!(yaml.contains("resources: [\"nodes\", \"pods\"]\n    verbs: [\"list\"]"), "{yaml}");
    assert!(yaml.contains("resources: [\"runs\"]\n    verbs: [\"get\", \"list\", \"watch\"]"), "{yaml}");
    assert!(yaml.contains("resources: [\"jobsets\"]\n    verbs: [\"create\", \"get\", \"list\", \"delete\"]"), "{yaml}");
    assert!(yaml.contains("resources: [\"configmaps\"]\n    verbs: [\"create\", \"get\", \"list\", \"delete\"]"), "{yaml}");
    assert!(yaml.contains("resources: [\"pods\", \"pods/log\"]\n    verbs: [\"get\", \"list\"]"), "{yaml}");
    assert!(yaml.contains("resourceNames: [\"kluge-runs\"]\n    verbs: [\"get\", \"patch\"]"), "{yaml}");
}

#[test]
fn the_researcher_role_is_unchanged() {
    let yaml = render(&[]);
    assert!(yaml.contains("name: kluge-researcher"), "{yaml}");
    assert!(yaml.contains("resources: [\"runs\"]\n    verbs: [\"create\", \"get\", \"list\", \"watch\"]"), "{yaml}");
}

#[test]
fn the_controller_can_be_placed() {
    let yaml = render(&[
        "--set-string",
        "controller.nodeSelector.kubernetes\\.io/hostname=desktop-control-plane",
    ]);
    assert!(yaml.contains("nodeSelector:\n        kubernetes.io/hostname: desktop-control-plane"), "{yaml}");
}

/// E28-T1: Kueue adds the flavor's tolerations to a pod it admits.
#[test]
fn the_flavor_tolerates_the_gpu_taint() {
    let out = render(&[]);
    let flavor = out.split("---").find(|doc| doc.contains("kind: ResourceFlavor")).unwrap();
    assert!(flavor.contains("    - key: nvidia.com/gpu\n      operator: Exists\n      effect: NoSchedule\n"), "{flavor}");
}

#[test]
fn the_controller_pulls_with_the_secret_it_is_given() {
    let yaml = render(&["--set", "controller.imagePullSecrets={ghcr-pull}"]);
    assert!(yaml.contains("imagePullSecrets:\n        - name: ghcr-pull\n"), "{yaml}");
    let plain = render(&[]);
    assert!(!plain.contains("imagePullSecrets"), "{plain}");
}
