//! E25-T8: a failed run's row has the exit code of the command.
use kluge_check::{lex, resolve, AdmitView, FsView};
use kluge_controller::{Run, State};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

fn state() -> State {
    State {
        context: Run {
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
        },
        runs: Vec::new(),
        cluster: kluge_controller::MemoryCluster::default(),
        apiserver: None,
        store: None,
        accounts: None,
        logins: Default::default(),
    }
}

fn pod(name: &str, label: &str, exit: Value, finished: &str) -> Value {
    let state = if exit.is_null() { json!({}) } else { json!({"terminated": {"exitCode": exit, "finishedAt": finished}}) };
    json!({"metadata": {"name": name, "namespace": "kluge", "labels": {label: "demo"}},
           "status": {"phase": "Failed", "containerStatuses": [{"state": state}]}})
}

/// An API server with one run, called `demo`, and these pods.
fn row(kind: &str, condition: &str, pods: Vec<Value>) -> (Value, Vec<String>) {
    let owner = json!({"metadata": {"name": "demo"}, "spec": {},
        "status": {"conditions": [{"type": condition, "status": "True"}]}});
    let (jobs, sets) = if kind == "job" { (vec![owner], vec![]) } else { (vec![], vec![owner]) };
    let lists = Arc::new((json!({"kind": "JobList", "items": jobs}), json!({"kind": "JobSetList", "items": sets}), json!({"kind": "PodList", "items": pods})));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let record = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut buf = [0u8; 65536];
            let n = stream.read(&mut buf).unwrap_or(0);
            let path = String::from_utf8_lossy(&buf[..n]).split_whitespace().nth(1).unwrap_or("").to_string();
            let body = match path.rsplit('/').next().unwrap() {
                "jobs" => lists.0.to_string(),
                "jobsets" => lists.1.to_string(),
                "pods" => lists.2.to_string(),
                "nodes" => json!({"kind": "NodeList", "items": []}).to_string(),
                _ => json!({"kind": "List", "items": []}).to_string(),
            };
            record.lock().unwrap().push(path);
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    let handle = kluge_controller::open(state().context).unwrap();
    kluge_controller::poll_once(&base, &mut handle.state.lock().unwrap()).unwrap();
    let mut stream = std::net::TcpStream::connect(handle.addr).unwrap();
    stream.write_all(b"GET /runs HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").unwrap();
    let mut text = String::new();
    stream.read_to_string(&mut text).unwrap();
    let rows: Value = serde_json::from_str(text.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    let seen = seen.lock().unwrap().clone();
    (rows[0].clone(), seen)
}

const JOB: &str = "batch.kubernetes.io/job-name";
const SET: &str = "jobset.sigs.k8s.io/jobset-name";

#[test]
fn a_failed_run_has_its_commands_code() {
    let (row, seen) = row("job", "Failed", vec![pod("a", JOB, json!(3), "2026-12-15T10:00:00Z")]);
    assert_eq!((&row["state"], &row["exit"]), (&json!("failed"), &json!(3)), "{row}");
    // A pod ends before its Job says so. Read in this order, a failed Job
    // always has its pod's code.
    let at = |end: &str| seen.iter().position(|path| path.ends_with(end)).unwrap();
    assert!(at("/jobs") < at("/pods") && at("/jobsets") < at("/pods"), "{seen:?}");
}

#[test]
fn the_machine_that_failed_first_is_the_one() {
    // The others were stopped because of it.
    let pods = vec![
        pod("a", SET, json!(143), "2026-12-15T10:00:05Z"),
        pod("b", SET, json!(4), "2026-12-15T10:00:01Z"),
        pod("c", SET, json!(0), "2026-12-15T10:00:00Z"),
    ];
    assert_eq!(row("set", "Failed", pods).0["exit"], json!(4));
}

#[test]
fn there_is_no_code_when_nothing_gave_one() {
    for (condition, code) in [("Failed", Value::Null), ("Failed", json!(0)), ("Complete", json!(0))] {
        let (row, _) = row("job", condition, vec![pod("a", JOB, code, "2026-12-15T10:00:00Z")]);
        assert_eq!(row.get("exit"), Some(&Value::Null), "{row}");
    }
}
