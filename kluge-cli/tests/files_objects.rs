//! E19-T9: `kluge files` leaves objects alone, against the real store.
use kluge_check::{lex, resolve, AdmitView, FsView, ObjectClient};
use kluge_cli::materialize;
use kluge_controller::{open, Run, TeamStore};

#[test]
fn a_fetched_object_is_not_written_back() {
    let top = std::env::temp_dir().join(format!("kluge-files-objects-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&top);
    let root = top.join("team");
    std::fs::create_dir_all(root.join("work/results")).unwrap();
    std::fs::write(root.join("work/results/model.pt"), b"epoch 1").unwrap();
    let store = TeamStore::open(&root, 1 << 30);
    let at = |path: &str| root.join(path).display().to_string();
    store.remember("demo", Some(&at("work")), Some(&at("work/results")));
    let handle = open(Run {
        spec: resolve(&[], &lex("run kluge\nfor 1h\n").unwrap(), &[]).unwrap(),
        view: AdmitView {
            allow: Vec::new(),
            require_digest: false,
            pull_ok: true,
            live_names: Vec::new(),
            teams: Vec::new(),
            caller: None,
            max_wall_secs: 3600,
        },
        nodes: Vec::new(),
        quota: 8,
        fs: FsView { root: root.display().to_string(), existing: Vec::new(), links: Vec::new() },
    })
    .unwrap();
    handle.state.lock().unwrap().store = Some(std::sync::Arc::new(store));
    let base = format!("http://{}", handle.addr);
    let (dir, local) = (top.join("laptop"), top.join("chunks"));
    // The laptop fetched epoch 1. The run has since written epoch 2.
    std::fs::create_dir_all(dir.join("work/results")).unwrap();
    std::fs::write(dir.join("work/results/model.pt"), b"epoch 1").unwrap();
    std::fs::write(root.join("work/results/model.pt"), b"epoch 2").unwrap();
    let report = materialize(&dir, &local, &base).unwrap();
    assert_eq!(report.uploaded, 0);
    assert_eq!(ObjectClient::new(&base).get_object("work/results/model.pt").unwrap(), b"epoch 2");
    // A new file beside it still goes up.
    std::fs::write(dir.join("work/results/note.txt"), b"mine").unwrap();
    assert_eq!(materialize(&dir, &local, &base).unwrap().uploaded, 1);
    let _ = std::fs::remove_dir_all(top);
}
