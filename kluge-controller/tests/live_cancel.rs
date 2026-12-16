use kluge_check::{lex, resolve, AdmitView, FsView};
use kluge_controller::{open, poll_once, Handle, Run, StoredRun};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

fn context() -> Run {
    Run {
        spec: resolve(&[], &lex("run t\nfor 1h\n").unwrap(), &[]).unwrap(),
        view: AdmitView {
            allow: vec!["busybox".to_string()],
            require_digest: false,
            pull_ok: true,
            teams: Vec::new(),
            caller: Some("ada".to_string()),
            max_wall_secs: 8 * 60 * 60,
        },
        nodes: Vec::new(),
        quota: 8,
        fs: FsView {
            root: "/scratch/kluge".to_string(),
            existing: vec!["/scratch/kluge".to_string()],
            links: Vec::new(),
        },
    }
}

const NODES: &str = r#"{"kind":"NodeList","items":[
{"metadata":{"name":"w1","labels":{"kluge.dev/gpu":"sim"}},"spec":{"taints":[{"key":"kluge.dev/pool","value":"reserved","effect":"NoSchedule"}]},"status":{"allocatable":{"nvidia.com/gpu":"4"}}}]}"#;

const RUNS: &str = r#"{"kind":"RunList","items":[{"metadata":{"name":"held"},"spec":{"text":"run sleep 600\non 1 sim\nfor 1h\nuse busybox\nname held\ndir /scratch/kluge\n"}}]}"#;

/// A recorded API server. `gone` answers every DELETE with 404.
fn apiserver(gone: bool) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let record = seen.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut buf = [0u8; 65536];
            let n = stream.read(&mut buf).unwrap_or(0);
            let text = String::from_utf8_lossy(&buf[..n]).to_string();
            let line = text.lines().next().unwrap_or("").to_string();
            let mut words = line.split_whitespace();
            let method = words.next().unwrap_or("").to_string();
            let path = words.next().unwrap_or("").to_string();
            record.lock().unwrap().push(format!("{method} {path}"));
            let (status, body) = match (method.as_str(), path.as_str()) {
                ("DELETE", _) if gone => ("404 Not Found", r#"{"kind":"Status","code":404}"#),
                ("DELETE", _) => ("200 OK", "{}"),
                ("GET", "/apis/jobset.x-k8s.io/v1alpha2/namespaces/kluge/jobsets/wide") => {
                    ("200 OK", r#"{"kind":"JobSet","metadata":{"name":"wide"}}"#)
                }
                ("GET", path) if path.contains("/jobsets/") => {
                    ("404 Not Found", r#"{"kind":"Status","code":404}"#)
                }
                ("GET", "/api/v1/nodes") => ("200 OK", NODES),
                ("GET", "/api/v1/pods") => ("200 OK", r#"{"kind":"PodList","items":[]}"#),
                ("GET", "/apis/kluge.dev/v1/namespaces/kluge/runs") => ("200 OK", RUNS),
                _ => ("200 OK", r#"{"items":[]}"#),
            };
            let raw = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(raw.as_bytes());
        }
    });
    (format!("http://{addr}"), seen)
}

fn controller(base: &str) -> Handle {
    let handle = open(context()).unwrap();
    {
        let mut state = handle.state.lock().unwrap();
        state.apiserver = Some(base.to_string());
        for name in ["held", "wide"] {
            state.runs.push(StoredRun {
                number: 0,
                from: String::new(),
                owner: String::new(),
                groups: Vec::new(),
                name: name.to_string(),
                yaml: String::new(),
                log: String::new(),
                deleted: false,
                exit: None,
                state: "running".to_string(),
                gpus: 1,
                started: std::time::SystemTime::now(),
                explain: String::new(),
                across: 1,
                wall: 0,
            });
        }
    }
    handle
}

fn call(handle: &Handle, method: &str, path: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(handle.addr).unwrap();
    let raw = format!("{method} {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
    stream.write_all(raw.as_bytes()).unwrap();
    let mut out = String::new();
    stream.read_to_string(&mut out).unwrap();
    let status = out.split(' ').nth(1).unwrap().parse().unwrap();
    (status, out.split("\r\n\r\n").nth(1).unwrap_or("").to_string())
}

fn deletes(seen: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
    seen.lock().unwrap().iter().filter(|line| line.starts_with("DELETE")).cloned().collect()
}

#[test]
fn cancel_deletes_the_job_then_the_configmap() {
    let (base, seen) = apiserver(false);
    let handle = controller(&base);
    assert_eq!(call(&handle, "DELETE", "/runs/held").0, 200);
    assert_eq!(
        deletes(&seen),
        [
            "DELETE /apis/batch/v1/namespaces/kluge/jobs/held?propagationPolicy=Background",
            "DELETE /api/v1/namespaces/kluge/configmaps/held-kluge",
        ]
    );
}

#[test]
fn cancel_deletes_a_jobset_when_the_run_is_one() {
    let (base, seen) = apiserver(false);
    let handle = controller(&base);
    assert_eq!(call(&handle, "DELETE", "/runs/wide").0, 200);
    assert_eq!(
        deletes(&seen),
        [
            "DELETE /apis/jobset.x-k8s.io/v1alpha2/namespaces/kluge/jobsets/wide?propagationPolicy=Background",
            "DELETE /api/v1/namespaces/kluge/configmaps/wide-kluge",
        ]
    );
}

#[test]
fn a_run_that_is_already_gone_is_still_cancelled() {
    let (base, seen) = apiserver(true);
    let handle = controller(&base);
    assert_eq!(call(&handle, "DELETE", "/runs/held").0, 200);
    assert_eq!(deletes(&seen).len(), 2);
    let (_, rows) = call(&handle, "GET", "/runs");
    let rows: Vec<serde_json::Value> = serde_json::from_str(&rows).unwrap();
    assert!(rows.iter().any(|row| row["name"] == "held" && row["state"] == "cancelled"), "{rows:?}");
}

#[test]
fn a_cancelled_run_is_listed_as_cancelled_and_is_not_posted_again() {
    let (base, seen) = apiserver(false);
    let handle = controller(&base);
    assert_eq!(call(&handle, "DELETE", "/runs/held").0, 200);
    poll_once(&base, &mut handle.state.lock().unwrap()).unwrap();
    poll_once(&base, &mut handle.state.lock().unwrap()).unwrap();
    let seen = seen.lock().unwrap();
    assert!(!seen.iter().any(|line| line.starts_with("POST")), "{seen:?}");
    drop(seen);
    let (_, rows) = call(&handle, "GET", "/runs");
    let rows: Vec<serde_json::Value> = serde_json::from_str(&rows).unwrap();
    assert!(rows.iter().any(|row| row["name"] == "held" && row["state"] == "cancelled"), "{rows:?}");
}
