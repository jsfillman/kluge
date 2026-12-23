use kluge_check::{lex, resolve, AdmitView, FsView};
use kluge_controller::{open, Run, StoredRun};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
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

const PODS: &str = r#"{"kind":"PodList","items":[
{"metadata":{"name":"pair-workers-1-0-bbbbb","namespace":"kluge","labels":{"jobset.sigs.k8s.io/jobset-name":"pair","jobset.sigs.k8s.io/job-index":"1","batch.kubernetes.io/job-name":"pair-workers-1"}}},
{"metadata":{"name":"pair-workers-0-0-aaaaa","namespace":"kluge","labels":{"jobset.sigs.k8s.io/jobset-name":"pair","jobset.sigs.k8s.io/job-index":"0","batch.kubernetes.io/job-name":"pair-workers-0"}}},
{"metadata":{"name":"say-x7k2p","namespace":"kluge","labels":{"batch.kubernetes.io/job-name":"say"}}},
{"metadata":{"name":"cold-9zzzz","namespace":"kluge","labels":{"batch.kubernetes.io/job-name":"cold"}}}]}"#;

/// A recorded API server: the pod list, and a log per pod.
fn apiserver() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let text = String::from_utf8_lossy(&buf[..n]).to_string();
            let path = text.split_whitespace().nth(1).unwrap_or("").to_string();
            let (status, body) = match path.as_str() {
                "/api/v1/namespaces/kluge/pods" => ("200 OK", PODS),
                "/api/v1/namespaces/kluge/pods/say-x7k2p/log" => ("200 OK", "hello from kluge\n"),
                "/api/v1/namespaces/kluge/pods/pair-workers-0-0-aaaaa/log" => ("200 OK", "rank 0\n"),
                "/api/v1/namespaces/kluge/pods/pair-workers-1-0-bbbbb/log" => ("200 OK", "rank 1\n"),
                "/api/v1/namespaces/kluge/pods/cold-9zzzz/log" => (
                    "400 Bad Request",
                    r#"{"kind":"Status","message":"container \"kluge\" in pod \"cold-9zzzz\" is waiting to start: ContainerCreating"}"#,
                ),
                _ => ("404 Not Found", "{}"),
            };
            let raw = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(raw.as_bytes());
        }
    });
    format!("http://{addr}")
}

fn logs(name: &str) -> (u16, String) {
    let handle = open(context()).unwrap();
    {
        let mut state = handle.state.lock().unwrap();
        state.apiserver = Some(apiserver());
        for run in ["say", "pair", "cold", "waiting"] {
            state.runs.push(StoredRun {
                number: 0,
                from: String::new(),
                owner: String::new(),
                groups: Vec::new(),
                name: run.to_string(),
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
    let mut stream = TcpStream::connect(handle.addr).unwrap();
    let raw = format!("GET /runs/{name}/logs HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
    stream.write_all(raw.as_bytes()).unwrap();
    let mut out = String::new();
    stream.read_to_string(&mut out).unwrap();
    let status = out.split(' ').nth(1).unwrap().parse().unwrap();
    (status, out.split("\r\n\r\n").nth(1).unwrap_or("").to_string())
}

#[test]
fn a_job_log_is_its_pod_log() {
    assert_eq!(logs("say"), (200, "hello from kluge\n".to_string()));
}

#[test]
fn a_jobset_log_is_rank_0() {
    assert_eq!(logs("pair"), (200, "rank 0\n".to_string()));
}

#[test]
fn a_run_with_no_pod_is_empty_and_200() {
    assert_eq!(logs("waiting"), (200, String::new()));
}

#[test]
fn a_pod_that_has_not_started_is_empty_and_200() {
    assert_eq!(logs("cold"), (200, String::new()));
}

#[test]
fn an_unknown_run_is_404() {
    assert_eq!(logs("nobody").0, 404);
}
