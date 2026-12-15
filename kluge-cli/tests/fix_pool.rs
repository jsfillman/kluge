//! E25-T2: `--fix` rewrites a shape from the pool the cluster reports.
use kluge_check::{lex, resolve, AdmitView, FsView, NodeFact};
use kluge_cli::main_with;
use kluge_controller::{open, Run};

fn two_of_four_sim() -> Run {
    Run {
        spec: resolve(&[], &lex("run t\nfor 1h\n").unwrap(), &[]).unwrap(),
        view: AdmitView {
            allow: Vec::new(),
            require_digest: false,
            pull_ok: true,
            live_names: Vec::new(),
            teams: Vec::new(),
            caller: Some("ada".to_string()),
            max_wall_secs: 3600,
        },
        nodes: (0..2)
            .map(|_| NodeFact {
                kind: "sim".to_string(),
                gpus: 4,
                healthy: true,
                free: true,
            })
            .collect(),
        quota: 8,
        fs: FsView {
            root: "/scratch".to_string(),
            existing: Vec::new(),
            links: Vec::new(),
        },
    }
}

fn file(tag: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!("fix-pool-{tag}-{}.kluge", std::process::id()));
    std::fs::write(&path, "run train.py\non 8 sim\nfor 1h\n").unwrap();
    path
}

fn args(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_string()).collect()
}

#[test]
fn fix_rewrites_the_shape_from_the_clusters_pool() {
    let handle = open(two_of_four_sim()).unwrap();
    let base = format!("http://{}", handle.addr);
    let path = file("api");
    let (code, out) = main_with(&args(&["kluge", "run", "--fix", path.to_str().unwrap()]), Some(&base));
    let body = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert!(body.contains("on 4 sim\n"), "{body}\n{out}");
    assert!(body.contains("across 2\n"), "{body}\n{out}");
    assert_eq!(code, 0, "{out}");
    assert!(handle.state.lock().unwrap().runs.is_empty(), "--fix submitted");
}

/// Sixteen `h100` is the shape the old built-in pool of eight machines of
/// eight `h100` would rewrite. With no address there is no pool to ask.
#[test]
fn fix_offers_no_shape_with_no_address() {
    for text in ["run train.py\non 8 sim\nfor 1h\n", "run train.py\non 16 h100\nfor 1h\n"] {
        let path = file("none");
        std::fs::write(&path, text).unwrap();
        let (_, out) = main_with(&args(&["kluge", "run", "--fix", path.to_str().unwrap()]), None);
        let body = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(body, text, "{out}");
        assert!(!out.contains("pool.shape"), "{out}");
    }
}
