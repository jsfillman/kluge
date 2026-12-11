use kluge_check::{render_workload, resolve, lex};

fn spec(extra: &str) -> kluge_check::Spec {
    let text = format!(
        "run train.py\non 8 h100\nfor 1h\nname ablation\nuse registry.example.com/train:latest\ndir /scratch/kernel-search\nwith NCCL_DEBUG=INFO\n{extra}"
    );
    let mut spec = resolve(&[], &lex(&text).unwrap(), &[]).unwrap();
    spec.cpus = Some("4".to_string());
    spec.memory = Some("16G".to_string());
    spec
}

#[test]
fn job_one_matches_fixture() {
    let expected = include_str!("fixtures/job-one.yaml");
    let rendered = render_workload(&spec(""));
    assert!(
        rendered.contains("kueue.x-k8s.io/queue-name: kluge"),
        "{rendered}"
    );
    assert!(rendered.contains("suspend: true"), "{rendered}");
    assert_eq!(rendered, expected);
}

#[test]
fn jobset_four_matches_fixture() {
    let expected = include_str!("fixtures/jobset-four.yaml");
    let rendered = render_workload(&spec("across 4\n"));
    assert!(
        rendered.contains("kueue.x-k8s.io/queue-name: kluge"),
        "{rendered}"
    );
    let child = rendered.split("replicatedJobs:").nth(1).unwrap_or("");
    assert!(child.contains("suspend: true"), "{rendered}");
    assert_eq!(rendered, expected);
}
