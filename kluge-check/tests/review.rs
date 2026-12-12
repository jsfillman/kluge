use kluge_check::{apply_auto, bounded_priority, review, review_with, ClaimWork, Evidence, PoolMachine};

fn claim(project: &str) -> ClaimWork {
    ClaimWork {
        project: project.to_string(),
        sentence: format!("project {project}"),
        dir: "/work".to_string(),
        into: "/work/out".to_string(),
    }
}

fn atlas() -> Evidence {
    Evidence {
        paths: vec!["/work/atlas/train.py".to_string()],
        commits: vec!["atlas: train the model".to_string()],
        admin_paths: vec!["/work/atlas/".to_string()],
        admin_keywords: vec!["atlas".to_string()],
    }
}

#[test]
fn a_toy_tree_does_not_take_the_project_bump() {
    let evidence = Evidence {
        paths: vec!["/work/toy.py".to_string()],
        commits: vec!["wip toy".to_string()],
        admin_paths: vec!["/work/atlas/".to_string()],
        admin_keywords: vec!["atlas".to_string()],
    };
    let decision = review(&claim("x"), &evidence);
    assert!(!decision.applies);
    assert!(decision.because.contains("toy.py") || decision.because.contains("wip toy") || !decision.because.is_empty());
}

#[test]
fn matching_paths_or_keywords_name_the_evidence() {
    let decision = review(&claim("x"), &atlas());
    assert!(decision.applies, "{}", decision.because);
    assert!(
        decision.because.contains("/work/atlas/train.py") || decision.because.contains("atlas: train"),
        "{}",
        decision.because
    );
}

#[test]
fn a_plugin_error_withholds_the_bump() {
    let decision = review_with(&claim("x"), &atlas(), |_, _| Err("plugin down".to_string()));
    assert!(!decision.applies);
    let allowed = review_with(&claim("x"), &atlas(), |claim, evidence| Ok(review(claim, evidence)));
    assert!(allowed.applies);
}

#[test]
fn priority_stays_inside_normal_and_the_window() {
    assert_eq!(bounded_priority(10, 50, false), 10);
    assert_eq!(bounded_priority(10, 50, true), 50);
    assert!(bounded_priority(10, 50, false) >= 10);
    assert!(bounded_priority(10, 50, true) <= 50);
}

#[test]
fn fix_does_not_rewrite_project() {
    let dir = std::env::temp_dir().join(format!("kluge-project-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("job.kluge");
    std::fs::write(&path, "run train.py\non 32 h100\nfor 1h\nproject atlas\n").unwrap();
    let pool = vec![PoolMachine {
        kind: "h100".to_string(),
        gpus: 8,
        count: 8,
    }];
    apply_auto(&path, &pool);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("project atlas"), "{text}");
    let _ = std::fs::remove_dir_all(dir);
}
