use kluge_check::{lex, render_assigned, render_workload, resolve};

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
fn assignment_sets_the_queue_and_priority() {
    let main = render_assigned(&spec(""), "kluge", 10);
    assert!(main.contains("kueue.x-k8s.io/queue-name: kluge\n"), "{main}");
    assert!(main.contains("kueue.x-k8s.io/priority: \"10\""), "{main}");
    let reserve = render_assigned(&spec(""), "kluge-small", 1);
    assert!(reserve.contains("kueue.x-k8s.io/queue-name: kluge-small"), "{reserve}");
    assert!(!reserve.contains("kueue.x-k8s.io/queue-name: kluge\n"), "{reserve}");
    let jobset = render_assigned(&spec("across 4\n"), "kluge-small", 1);
    assert!(jobset.contains("kueue.x-k8s.io/queue-name: kluge-small"), "{jobset}");
    assert!(jobset.contains("kueue.x-k8s.io/priority: \"1\""), "{jobset}");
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

fn bare(extra: &str) -> kluge_check::Spec {
    let text = format!(
        "run train.py\non 1 sim\nfor 1h\nname demo\nuse busybox\ndir /scratch/kluge/demo\n{extra}"
    );
    resolve(&[], &lex(&text).unwrap(), &[]).unwrap()
}

fn local_site() -> kluge_check::Site {
    kluge_check::Site {
        root: Some("/scratch/kluge".to_string()),
        claim: "shared".to_string(),
        memory: "256Mi".to_string(),
        person: None,
    }
}

#[test]
fn the_claim_is_mounted_at_the_team_root() {
    let yaml = kluge_check::render_at(&bare(""), "kluge", 0, &local_site());
    assert!(yaml.contains("- name: team\n          mountPath: /scratch/kluge\n"), "{yaml}");
    assert!(yaml.contains("workingDir: /scratch/kluge/demo\n"), "{yaml}");
    assert!(yaml.contains("claimName: shared\n"), "{yaml}");
}

#[test]
fn a_run_with_no_memory_gets_the_team_memory() {
    let yaml = kluge_check::render_at(&bare(""), "kluge", 0, &local_site());
    assert_eq!(yaml.matches("memory: 256Mi\n").count(), 2, "{yaml}");
    assert!(yaml.contains("sizeLimit: 128Mi\n"), "{yaml}");
}

#[test]
fn a_run_that_names_memory_keeps_it() {
    let mut spec = bare("");
    spec.memory = Some("2Gi".to_string());
    let yaml = kluge_check::render_at(&spec, "kluge", 0, &local_site());
    assert_eq!(yaml.matches("memory: 2Gi\n").count(), 2, "{yaml}");
    assert!(yaml.contains("sizeLimit: 1Gi\n"), "{yaml}");
}

#[test]
fn the_default_site_is_the_claim_team_and_16gi() {
    let site = kluge_check::Site::default();
    assert_eq!(site.claim, "team");
    assert_eq!(site.memory, "16Gi");
    let yaml = kluge_check::render_at(&bare(""), "kluge", 0, &site);
    assert_eq!(yaml, render_workload(&bare("")));
    assert!(yaml.contains("sizeLimit: 8Gi\n"), "{yaml}");
}

#[test]
fn a_two_machine_run_mounts_the_root_too() {
    let yaml = kluge_check::render_at(&bare("across 2\n"), "kluge", 0, &local_site());
    assert!(yaml.contains("mountPath: /scratch/kluge\n"), "{yaml}");
    assert!(yaml.contains("claimName: shared\n"), "{yaml}");
}

#[test]
fn argv_items_are_quoted_strings() {
    let mut spec = bare("");
    spec.run = vec!["true".to_string(), "1".to_string(), "say \"hi\"".to_string()];
    let yaml = kluge_check::render_at(&spec, "kluge", 0, &local_site());
    assert!(
        yaml.contains("command:\n        - \"true\"\n        - \"1\"\n        - \"say \\\"hi\\\"\"\n"),
        "{yaml}"
    );
}

#[test]
fn a_two_machine_argv_is_quoted_too() {
    let mut spec = bare("across 2\n");
    spec.run = vec!["true".to_string()];
    let yaml = kluge_check::render_at(&spec, "kluge", 0, &local_site());
    assert!(yaml.contains("command:\n              - \"true\"\n"), "{yaml}");
}

#[test]
fn a_failed_run_is_not_retried() {
    let job = kluge_check::render_at(&bare(""), "kluge", 0, &local_site());
    assert!(job.contains("\n  suspend: true\n  backoffLimit: 0\n"), "{job}");
    let jobset = kluge_check::render_at(&bare("across 2\n"), "kluge", 0, &local_site());
    assert!(jobset.contains("\n        suspend: true\n        backoffLimit: 0\n"), "{jobset}");
}
