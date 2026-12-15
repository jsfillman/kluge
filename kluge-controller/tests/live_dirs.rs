use kluge_check::{lex, resolve, AdmitView, Code, FsView};
use kluge_controller::{admit, Run};

fn run(root: &std::path::Path, dir: &std::path::Path) -> Run {
    let text = format!(
        "run train.py\non 1 sim\nfor 1h\nuse busybox\nname demo\ndir {}\n",
        dir.display()
    );
    Run {
        spec: resolve(&[], &lex(&text).unwrap(), &[]).unwrap(),
        view: AdmitView {
            allow: vec![String::new()],
            require_digest: false,
            pull_ok: true,
            live_names: Vec::new(),
            teams: Vec::new(),
            caller: Some("ada".to_string()),
            max_wall_secs: 8 * 60 * 60,
        },
        nodes: Vec::new(),
        quota: 8,
        fs: FsView {
            root: root.display().to_string(),
            existing: Vec::new(),
            links: Vec::new(),
        },
    }
}

fn path_codes(run: &Run) -> Vec<Code> {
    admit(run)
        .diagnostics
        .iter()
        .map(|item| item.code)
        .filter(|code| matches!(code, Code::PathMissing | Code::PathEscape))
        .collect()
}

fn root(name: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("kluge-live-dirs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root.canonicalize().unwrap()
}

#[test]
fn a_directory_that_exists_below_the_root_is_accepted() {
    let root = root("exists");
    std::fs::create_dir(root.join("demo")).unwrap();
    assert!(path_codes(&run(&root, &root.join("demo"))).is_empty());
}

#[test]
fn a_directory_that_does_not_exist_is_missing() {
    let root = root("absent");
    assert_eq!(path_codes(&run(&root, &root.join("absent"))), vec![Code::PathMissing]);
}

#[test]
fn a_directory_made_later_is_accepted() {
    let root = root("later");
    let run = run(&root, &root.join("later"));
    assert_eq!(path_codes(&run), vec![Code::PathMissing]);
    std::fs::create_dir(root.join("later")).unwrap();
    assert!(path_codes(&run).is_empty());
}

#[test]
fn a_directory_outside_the_root_escapes() {
    let root = root("escape");
    assert_eq!(path_codes(&run(&root, std::path::Path::new("/tmp"))), vec![Code::PathEscape]);
}
