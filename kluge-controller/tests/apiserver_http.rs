use kluge_check::{lex, resolve, AdmitView, FsView};
use kluge_controller::{poll_once, Run, State};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

fn state(base: String) -> State {
    State {
        context: Run {
            spec: resolve(&[], &lex("run t\nfor 1h\n").unwrap(), &[]).unwrap(),
            view: AdmitView {
                allow: vec!["registry.example.com/".to_string()],
                require_digest: false,
                pull_ok: true,
                teams: vec!["kernel-search".to_string()],
                caller: Some("ada".to_string()),
                max_wall_secs: 8 * 60 * 60,
            },
            nodes: Vec::new(),
            quota: 64,
            fs: FsView {
                root: "/scratch/team".to_string(),
                existing: vec!["/scratch/team".to_string()],
                links: Vec::new(),
            },
        },
        runs: Vec::new(),
        cluster: kluge_controller::MemoryCluster::default(),
        apiserver: Some(base),
        store: None,
        accounts: None,
        logins: Default::default(),
    }
}

const NODES: &str = r#"{"items":[{"metadata":{"name":"n1","labels":{"kluge.dev/gpu":"h100"}},"spec":{"taints":[{"key":"kluge.dev/pool","value":"reserved","effect":"NoSchedule"}]},"status":{"allocatable":{"nvidia.com/gpu":"8"}}}]}"#;

const GOOD: &str = r#"{"items":[{"metadata":{"name":"sample"},"spec":{"text":"run train.py\non 8 h100\nfor 1h\nuse registry.example.com/train:1\nteam kernel-search\nname sample\ndir /scratch/team\n"}}]}"#;

const FORBIDDEN: &str = r#"{"kind":"Status","status":"Failure","message":"jobs.batch is forbidden","code":403}"#;

fn chunked(body: &str) -> String {
    let (first, second) = body.split_at(body.len() / 2);
    format!(
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{:x}\r\n{first}\r\n{:x}\r\n{second}\r\n0\r\n\r\n",
        first.len(),
        second.len()
    )
}

fn plain(status: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn serve(get_nodes: fn() -> String, post: fn() -> String) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let posted = Arc::new(Mutex::new(Vec::new()));
    let record = posted.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut buf = [0u8; 65536];
            let n = stream.read(&mut buf).unwrap_or(0);
            let text = String::from_utf8_lossy(&buf[..n]).to_string();
            let path = text.split_whitespace().nth(1).unwrap_or("").to_string();
            let method = text.split_whitespace().next().unwrap_or("").to_string();
            let raw = if method == "POST" {
                record.lock().unwrap().push(text);
                post()
            } else if path == "/api/v1/nodes" {
                get_nodes()
            } else if path == "/api/v1/pods" {
                chunked(r#"{"items":[]}"#)
            } else {
                chunked(GOOD)
            };
            let _ = stream.write_all(raw.as_bytes());
        }
    });
    (format!("http://{addr}"), posted)
}

#[test]
fn a_chunked_body_is_decoded() {
    let (base, _) = serve(|| chunked(NODES), || plain("201 Created", "{}"));
    let mut state = state(base.clone());
    poll_once(&base, &mut state).unwrap();
    assert_eq!(state.context.nodes.len(), 1);
    assert_eq!(state.runs.len(), 1);
}

#[test]
fn a_refused_get_is_an_error_with_the_body() {
    let (base, _) = serve(|| plain("403 Forbidden", FORBIDDEN), || plain("201 Created", "{}"));
    let mut state = state(base.clone());
    let err = poll_once(&base, &mut state).unwrap_err();
    assert!(err.contains("403"), "{err}");
    assert!(err.contains("forbidden"), "{err}");
}

#[test]
fn a_create_is_sent_as_yaml() {
    let (base, posted) = serve(|| chunked(NODES), || plain("201 Created", "{}"));
    let mut state = state(base.clone());
    poll_once(&base, &mut state).unwrap();
    let posted = posted.lock().unwrap();
    assert!(!posted.is_empty());
    for request in posted.iter() {
        assert!(request.contains("Content-Type: application/yaml\r\n"), "{request}");
    }
}

#[test]
fn a_refused_create_is_returned() {
    let (base, _) = serve(|| chunked(NODES), || plain("403 Forbidden", FORBIDDEN));
    let cluster = kluge_controller::HttpCluster { base };
    let err = cluster.create("apiVersion: batch/v1\nkind: Job\nmetadata:\n  name: x\n").unwrap_err();
    assert!(err.contains("403"), "{err}");
    assert!(err.contains("jobs.batch is forbidden"), "{err}");
}

#[test]
fn a_refused_create_is_the_explain_line() {
    let (base, _) = serve(|| chunked(NODES), || plain("403 Forbidden", FORBIDDEN));
    let mut state = state(base.clone());
    poll_once(&base, &mut state).unwrap();
    assert_eq!(state.runs.len(), 1);
    assert!(state.runs[0].explain.contains("403"), "{}", state.runs[0].explain);
    assert!(state.runs[0].explain.contains("jobs.batch is forbidden"), "{}", state.runs[0].explain);
}
