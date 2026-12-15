use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

fn serve(status: &'static str) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let record = seen.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut buf = [0u8; 65536];
            let n = stream.read(&mut buf).unwrap_or(0);
            record.lock().unwrap().push(String::from_utf8_lossy(&buf[..n]).to_string());
            let body = "{}";
            let raw = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(raw.as_bytes());
        }
    });
    (format!("http://{addr}"), seen)
}

#[test]
fn the_bundle_is_patched_into_the_webhook_configuration() {
    let (base, seen) = serve("200 OK");
    let material = kluge_controller::mint_webhook();
    kluge_controller::patch_webhook(&base, &material.ca_bundle).unwrap();
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1, "{seen:?}");
    let request = &seen[0];
    assert!(
        request.starts_with(
            "PATCH /apis/admissionregistration.k8s.io/v1/validatingwebhookconfigurations/kluge-runs HTTP/1.1\r\n"
        ),
        "{request}"
    );
    assert!(request.contains("Content-Type: application/json-patch+json\r\n"), "{request}");
    assert!(request.contains("/webhooks/0/clientConfig/caBundle"), "{request}");
    assert!(request.contains(&material.ca_bundle), "{request}");
}

#[test]
fn a_refused_patch_is_an_error() {
    let (base, _) = serve("403 Forbidden");
    let err = kluge_controller::patch_webhook(&base, "abc").unwrap_err();
    assert!(err.contains("403"), "{err}");
}

#[test]
fn the_chart_names_the_port_and_leaves_the_bundle_to_the_controller() {
    let chart = concat!(env!("CARGO_MANIFEST_DIR"), "/../deploy/kluge");
    let out = std::process::Command::new("helm")
        .args(["template", "kluge", chart])
        .output()
        .expect("helm on PATH");
    let yaml = String::from_utf8(out.stdout).unwrap();
    let webhook = yaml.split("kind: ValidatingWebhookConfiguration").nth(1).unwrap();
    assert!(webhook.contains("        port: 8443\n"), "{webhook}");
    assert!(!webhook.contains("caBundle"), "{webhook}");
    let pinned = std::process::Command::new("helm")
        .args(["template", "kluge", chart, "--set", "webhook.caBundle=QUJD"])
        .output()
        .unwrap();
    assert!(String::from_utf8(pinned.stdout).unwrap().contains("caBundle: \"QUJD\""));
}

#[allow(dead_code, unused_imports)]
mod api {
    use kluge_check::{lex, resolve, AdmitView, FsView, NodeFact};
    use kluge_controller::{serve, Run};
    use std::io::{Read, Write};
    use std::net::TcpStream;

    pub fn context() -> Run {
        Run {
            spec: resolve(&[], &lex("run t\nfor 1h\n").unwrap(), &[]).unwrap(),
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

    pub fn post(addr: std::net::SocketAddr, path: &str, body: &str) -> (u16, String) {
        let mut stream = TcpStream::connect(addr).unwrap();
        let request = format!(
            "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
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

    const BAD: &str = "run train.py\non 32 h100\nfor 1h\nuse registry.example.com/train:1\nteam kernel-search\nname ok\ndir /scratch/team\n";
    const GOOD: &str = "run train.py\non 8 h100\nfor 1h\nuse registry.example.com/train:1\nteam kernel-search\nname ok\ndir /scratch/team\n";
}

#[test]
fn the_admit_path_may_carry_a_query() {
    let addr = kluge_controller::serve(api::context()).unwrap();
    let review = r#"{"apiVersion":"admission.k8s.io/v1","kind":"AdmissionReview","request":{"uid":"u1","object":{"spec":{"text":"run train.py\non 32 h100\nfor 1h\n"}}}}"#;
    let (status, body) = api::post(addr, "/admit?timeout=10s", review);
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("\"uid\":\"u1\""), "{body}");
    assert!(body.contains("\"allowed\":false"), "{body}");
}
