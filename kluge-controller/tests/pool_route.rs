//! E25-T2: `GET /pool` returns the machines the controller last read.
use kluge_check::{lex, resolve, AdmitView, FsView, NodeFact};
use kluge_controller::{serve, Run};
use std::io::{Read, Write};

fn context() -> Run {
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

#[test]
fn the_pool_route_lists_the_machines() {
    let addr = serve(context()).unwrap();
    let mut stream = std::net::TcpStream::connect(addr).unwrap();
    stream
        .write_all(b"GET /pool HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .unwrap();
    let mut buf = String::new();
    stream.read_to_string(&mut buf).unwrap();
    let (head, body) = buf.split_once("\r\n\r\n").unwrap();
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    let pool: serde_json::Value = serde_json::from_str(body).unwrap();
    assert_eq!(pool, serde_json::json!([{"kind": "sim", "gpus": 4, "count": 2}]));
}
