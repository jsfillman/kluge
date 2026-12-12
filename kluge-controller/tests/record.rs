use kluge_check::{lex, resolve, AdmitView, FsView, NodeFact};
use kluge_controller::{open, Run};
use std::io::{Read, Write};

fn context(text: &str) -> Run {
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
        quota: 64,
        fs: FsView {
            root: "/scratch/team".to_string(),
            existing: vec!["/scratch/team".to_string()],
            links: Vec::new(),
        },
    }
}

const GOOD: &str = "run train.py\non 8 h100\nfor 1h\nuse registry.example.com/train:1\nteam kernel-search\nname sample\ndir /scratch/team\n";

fn exchange(addr: std::net::SocketAddr, method: &str, path: &str, body: &str) -> (u16, String) {
    let mut stream = std::net::TcpStream::connect(addr).unwrap();
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).unwrap();
    let mut buf = String::new();
    stream.read_to_string(&mut buf).unwrap();
    let (head, body) = buf.split_once("\r\n\r\n").unwrap_or(("", &buf));
    let status = head
        .split_whitespace()
        .nth(1)
        .unwrap_or("0")
        .parse()
        .unwrap_or(0);
    (status, body.to_string())
}

#[test]
fn a_new_run_starts_pending_with_columns() {
    let handle = open(context(GOOD)).unwrap();
    let spec = serde_json::to_string(&context(GOOD).spec).unwrap();
    let (status, body) = exchange(handle.addr, "POST", "/runs", &spec);
    assert_eq!(status, 200, "{body}");
    let (status, listed) = exchange(handle.addr, "GET", "/runs", "");
    assert_eq!(status, 200, "{listed}");
    let rows: serde_json::Value =
        serde_json::from_str(&listed).expect("GET /runs should return the column record");
    let row = &rows[0];
    assert_eq!(row["name"], "sample");
    assert_eq!(row["state"], "pending");
    assert_eq!(row["gpus"], 8);
    assert!(row["age"].as_u64().is_some(), "{listed}");
    assert!(row["explain"].is_string(), "{listed}");
}
