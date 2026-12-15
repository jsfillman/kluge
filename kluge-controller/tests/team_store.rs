//! E19-T9: the controller answers the storage protocol over the team root.
use kluge_check::{chunk_digest, lex, resolve, AdmitView, CacheClient, FsView, ObjectClient};
use kluge_controller::{open, Handle, Run, TeamStore};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const SPILL: u64 = 1000;

fn root(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("kluge-team-store-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root.canonicalize().unwrap()
}

fn write(root: &Path, path: &str, bytes: &[u8]) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn api(root: &Path, store: Option<TeamStore>) -> (Handle, String) {
    let handle = open(Run {
        spec: resolve(&[], &lex("run kluge\nfor 1h\n").unwrap(), &[]).unwrap(),
        view: AdmitView {
            allow: vec![String::new()],
            require_digest: false,
            pull_ok: true,
            live_names: Vec::new(),
            teams: Vec::new(),
            caller: Some("kluge".to_string()),
            max_wall_secs: 8 * 60 * 60,
        },
        nodes: Vec::new(),
        quota: 8,
        fs: FsView { root: root.display().to_string(), existing: Vec::new(), links: Vec::new() },
    })
    .unwrap();
    handle.state.lock().unwrap().store = store.map(Arc::new);
    let base = format!("http://{}", handle.addr);
    (handle, base)
}

/// A store that knows one run: `dir` is `work`, `into` is `work/results`.
fn known(root: &Path) -> TeamStore {
    let store = TeamStore::open(root, SPILL);
    let at = |path: &str| root.join(path).display().to_string();
    store.remember("demo", Some(&at("work")), Some(&at("work/results")));
    store
}

fn paths(base: &str) -> Vec<String> {
    CacheClient::new(base).list_files("").unwrap().into_iter().map(|file| file.path).collect()
}

fn keys(base: &str) -> Vec<String> {
    ObjectClient::new(base).list_objects("").unwrap().into_iter().map(|item| item.key).collect()
}

/// One raw request. The clients encode paths, and a refusal is about raw ones.
fn status(base: &str, method: &str, path: &str, body: &str) -> u16 {
    use std::io::{Read, Write};
    let host = base.trim_start_matches("http://");
    let mut stream = std::net::TcpStream::connect(host).unwrap();
    write!(stream, "{method} {path} HTTP/1.1\r\nHost: {host}\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    let mut out = String::new();
    stream.read_to_string(&mut out).unwrap();
    out.split_whitespace().nth(1).unwrap().parse().unwrap()
}

#[test]
fn only_what_a_run_declared_is_offered() {
    let root = root("offered");
    write(&root, "work/train.py", b"print(1)");
    write(&root, "work/sub/a b.txt", b"spaces");
    write(&root, "work/results/a.pt", b"\xff\x00weights");
    write(&root, "work/big.bin", &vec![7u8; SPILL as usize + 1]);
    write(&root, "work/.kluge/demo/srun", b"hidden");
    write(&root, "secret/other.ckpt", b"not declared");
    std::os::unix::fs::symlink(root.join("secret"), root.join("work/link")).unwrap();
    let (_handle, base) = api(&root, Some(known(&root)));
    assert_eq!(paths(&base), ["work/sub/a b.txt", "work/train.py"]);
    assert_eq!(keys(&base), ["work/big.bin", "work/results/a.pt"]);
    // A file over the spill size is listed without being read.
    let listed = ObjectClient::new(&base).list_objects("work/").unwrap();
    assert_eq!(listed[0].digest, "");
    assert_eq!(listed[1].digest, chunk_digest(b"\xff\x00weights"));
    let (size, digest) = ObjectClient::new(&base).head_object("work/big.bin").unwrap();
    assert_eq!((size, digest), (SPILL + 1, chunk_digest(&vec![7u8; SPILL as usize + 1])));
    assert_eq!(ObjectClient::new(&base).get_object("work/results/a.pt").unwrap(), b"\xff\x00weights");
    // Not offered, so not readable by name either.
    assert!(ObjectClient::new(&base).get_object("secret/other.ckpt").is_err());
}

#[test]
fn a_file_put_through_the_api_is_a_file_in_the_tree() {
    use std::os::unix::fs::PermissionsExt;
    let root = root("put");
    let (_handle, base) = api(&root, Some(known(&root)));
    let client = CacheClient::new(&base);
    let bytes = b"#!/bin/sh\n\xfe\xff";
    let digest = chunk_digest(bytes);
    client.put_chunk(&digest, bytes).unwrap();
    client.put_file("new dir/run.sh", &digest, bytes.len() as u64, "755").unwrap();
    let at = root.join("new dir/run.sh");
    assert_eq!(std::fs::read(&at).unwrap(), bytes);
    assert_eq!(std::fs::metadata(&at).unwrap().permissions().mode() & 0o777, 0o755);
    assert_eq!(paths(&base), ["new dir/run.sh"]);
    assert_eq!(client.get_chunk(&digest).unwrap(), bytes);
    // The chunk is the file as it is now. A changed file has another.
    std::fs::write(&at, b"changed by a run").unwrap();
    assert!(client.get_chunk(&digest).is_err());
    assert_eq!(client.list_files("").unwrap()[0].digest, chunk_digest(b"changed by a run"));
    // A record for a chunk nobody has is refused.
    assert!(client.put_file("x", &chunk_digest(b"nobody"), 6, "644").is_err());
    assert!(client.put_chunk(&chunk_digest(b"one"), b"two").is_err());
}

#[test]
fn a_chunk_continues_where_it_stopped() {
    let root = root("range");
    let (_handle, base) = api(&root, Some(known(&root)));
    let client = CacheClient::new(&base);
    let digest = chunk_digest(b"hello world");
    client.put_range(&digest, 0, 11, b"hello ").unwrap();
    assert!(client.put_file("work/a", &digest, 11, "644").is_err(), "half a chunk");
    assert!(client.put_range(&digest, 8, 11, b"rld").is_err(), "a gap");
    client.put_range(&digest, 6, 11, b"world").unwrap();
    client.put_file("work/a", &digest, 11, "644").unwrap();
    assert_eq!(std::fs::read(root.join("work/a")).unwrap(), b"hello world");
}

#[test]
fn a_path_does_not_leave_the_root() {
    let root = root("escape");
    let outside = root.parent().unwrap().join(format!("outside-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&outside);
    std::fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("door")).unwrap();
    let (_handle, base) = api(&root, Some(known(&root)));
    for path in ["../x", "%2e%2e/x", "/etc/x", "a/../../x", "door/x", ".kluge-cache/runs/x", "a/.kluge/x", ""] {
        assert_eq!(status(&base, "PUT", &format!("/objects/{path}"), "x"), 400, "{path}");
    }
    for digest in ["../../x", "zz", ""] {
        assert_eq!(status(&base, "PUT", &format!("/chunks/{digest}"), "x"), 400, "{digest}");
    }
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
    assert!(!root.parent().unwrap().join("x").exists());
}

#[test]
fn outputs_are_the_files_under_the_runs_into() {
    let root = root("outputs");
    write(&root, "work/results/a.pt", b"weights");
    write(&root, "work/train.py", b"print(1)");
    let (handle, base) = api(&root, Some(known(&root)));
    let body = |name: &str| {
        use std::io::{Read, Write};
        let mut stream = std::net::TcpStream::connect(handle.addr).unwrap();
        write!(stream, "GET /runs/{name}/outputs HTTP/1.1\r\n\r\n").unwrap();
        let mut out = String::new();
        stream.read_to_string(&mut out).unwrap();
        out.split_once("\r\n\r\n").unwrap().1.to_string()
    };
    let rows: serde_json::Value = serde_json::from_str(&body("demo")).unwrap();
    assert_eq!(rows, serde_json::json!([{ "path": "work/results/a.pt", "size": 7, "digest": chunk_digest(b"weights") }]));
    assert_eq!(status(&base, "GET", "/runs/nobody/outputs", ""), 404);
}

#[test]
fn the_offer_survives_a_restart() {
    let root = root("restart");
    write(&root, "work/train.py", b"print(1)");
    {
        let (_handle, base) = api(&root, Some(known(&root)));
        ObjectClient::new(&base).put_object("inbox/data.bin", b"\x00\x01").unwrap();
    }
    let (_handle, base) = api(&root, Some(TeamStore::open(&root, SPILL)));
    assert_eq!(paths(&base), ["inbox/data.bin", "work/train.py"]);
}

#[test]
fn an_accepted_run_is_remembered() {
    let root = root("accepted");
    write(&root, "work/train.py", b"print(1)");
    let (handle, base) = api(&root, Some(TeamStore::open(&root, SPILL)));
    handle.state.lock().unwrap().context.nodes = vec![kluge_check::NodeFact {
        kind: "sim".to_string(),
        gpus: 4,
        healthy: true,
        free: true,
    }];
    assert!(paths(&base).is_empty());
    let text = format!("run train.py\non 1 sim\nfor 1h\nuse busybox\nname demo\ndir {}\n", root.join("work").display());
    let spec = resolve(&[], &lex(&text).unwrap(), &[]).unwrap();
    assert_eq!(status(&base, "POST", "/runs", &serde_json::to_string(&spec).unwrap()), 200);
    assert_eq!(paths(&base), ["work/train.py"]);
}

#[test]
fn nothing_is_offered_by_default() {
    let root = root("default");
    let (_handle, base) = api(&root, None);
    for path in ["/files", "/objects", "/chunks/aa", "/runs/demo/outputs"] {
        assert_eq!(status(&base, "GET", path, ""), 404, "{path}");
    }
}
