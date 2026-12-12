use kluge_check::{lex, resolve, AdmitView, Code, FsView, NodeFact};
use kluge_controller::{admit, team_quota, Run};

fn run(text: &str, quota: u32) -> Run {
    Run {
        spec: resolve(&[], &lex(text).unwrap(), &[]).unwrap(),
        view: AdmitView {
            allow: vec!["registry.example.com/".to_string()],
            require_digest: false,
            pull_ok: true,
            live_names: Vec::new(),
            teams: vec!["kernel-search".to_string()],
            caller: Some("ada".to_string()),
            max_wall_secs: 8 * 60 * 60,
        },
        nodes: (0..8)
            .map(|_| NodeFact {
                kind: "h100".to_string(),
                gpus: 8,
                healthy: true,
                free: true,
            })
            .collect(),
        quota,
        fs: FsView {
            root: "/scratch/team".to_string(),
            existing: vec!["/scratch/team".to_string()],
            links: Vec::new(),
        },
    }
}

const SENTENCE: &str = "run train.py\non 8 h100\nacross 4\nfor 1h\nuse registry.example.com/train:1\nteam kernel-search\nname sample\ndir /scratch/team\n";

#[test]
fn unset_quota_stays_unlimited_and_the_chart_passes_max_gpus() {
    assert_eq!(team_quota(None), u32::MAX);
    assert_eq!(team_quota(Some("8")), 8);
    let chart = include_str!("../../deploy/kluge/templates/controller.yaml");
    assert!(chart.contains("KLUGE_TEAM_MAX_GPUS"), "{chart}");
    assert!(chart.contains("team.maxGpus"), "{chart}");
}

#[test]
fn quota_eight_refuses_and_thirty_two_accepts() {
    let refused = admit(&run(SENTENCE, team_quota(Some("8"))));
    assert!(!refused.accepted);
    assert!(
        refused
            .diagnostics
            .iter()
            .any(|item| item.code == Code::PoolCapacity),
        "{:?}",
        refused.diagnostics
    );
    let accepted = admit(&run(SENTENCE, team_quota(Some("32"))));
    assert!(accepted.accepted, "{:?}", accepted.diagnostics);
}
