//! The lists under fixtures/live were recorded from the docker-desktop
//! cluster on 2026-12-14 and trimmed to the fields the controller reads.
use kluge_check::{lex, resolve, AdmitView, FsView};
use kluge_controller::{poll_once, Run, State, StoredRun};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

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

fn stored(name: &str) -> StoredRun {
    StoredRun {
        number: 0,
        from: String::new(),
        owner: String::new(),
        groups: Vec::new(),
        name: name.to_string(),
        yaml: String::new(),
        log: String::new(),
        deleted: false,
        exit: None,
        state: "pending".to_string(),
        gpus: 1,
        started: std::time::SystemTime::now(),
        explain: "0 of 2 machines are free".to_string(),
        across: 1,
        wall: 0,
    }
}

const NODES: &str = r#"{"kind":"NodeList","items":[
{"metadata":{"name":"w1","labels":{"kluge.dev/gpu":"sim"}},"spec":{"taints":[{"key":"kluge.dev/pool","value":"reserved","effect":"NoSchedule"}]},"status":{"allocatable":{"nvidia.com/gpu":"4"}}},
{"metadata":{"name":"w2","labels":{"kluge.dev/gpu":"sim"}},"spec":{"taints":[{"key":"kluge.dev/pool","value":"reserved","effect":"NoSchedule"}]},"status":{"allocatable":{"nvidia.com/gpu":"4"}}}]}"#;

fn fixture(kind: &str, when: &str) -> String {
    let path = format!(
        "{}/tests/fixtures/live/{kind}-{when}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(path).unwrap()
}

/// A recorded API server. Returns its address and the request lines it saw.
fn serve(when: &'static str, runs: &'static str) -> (String, Arc<Mutex<Vec<String>>>) {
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
            let path = line.split_whitespace().nth(1).unwrap_or("").to_string();
            record.lock().unwrap().push(line);
            let body = match path.as_str() {
                "/api/v1/nodes" => NODES.to_string(),
                "/api/v1/pods" => fixture("pods", when),
                "/apis/batch/v1/namespaces/kluge/jobs" => fixture("jobs", when),
                "/apis/jobset.x-k8s.io/v1alpha2/namespaces/kluge/jobsets" => fixture("jobsets", when),
                "/apis/kueue.x-k8s.io/v1beta1/namespaces/kluge/workloads" => fixture("workloads", when),
                _ => runs.to_string(),
            };
            let raw = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(raw.as_bytes());
        }
    });
    (format!("http://{addr}"), seen)
}

const NO_RUNS: &str = r#"{"kind":"RunList","items":[]}"#;

fn of<'a>(state: &'a State, name: &str) -> &'a StoredRun {
    state.runs.iter().find(|run| run.name == name).unwrap_or_else(|| panic!("no run {name}"))
}

#[test]
fn each_state_is_read_from_the_lists() {
    let (base, _) = serve("mid", NO_RUNS);
    let mut state = state();
    for name in ["bad", "good", "held", "wide"] {
        state.runs.push(stored(name));
    }
    poll_once(&base, &mut state).unwrap();
    assert_eq!(of(&state, "bad").state, "failed");
    assert_eq!(of(&state, "good").state, "succeeded");
    assert_eq!(of(&state, "held").state, "running");
    assert_eq!(of(&state, "wide").state, "pending");
}

#[test]
fn a_finished_jobset_is_succeeded() {
    let (base, _) = serve("end", NO_RUNS);
    let mut state = state();
    state.runs.push(stored("wide"));
    poll_once(&base, &mut state).unwrap();
    assert_eq!(of(&state, "wide").state, "succeeded");
}

#[test]
fn a_cancelled_run_is_cancelled_whatever_the_lists_say() {
    let (base, _) = serve("mid", NO_RUNS);
    let mut state = state();
    state.runs.push(StoredRun { deleted: true, ..stored("held") });
    poll_once(&base, &mut state).unwrap();
    assert_eq!(of(&state, "held").state, "cancelled");
}

#[test]
fn a_pending_run_explains_with_the_workload_and_the_rest_explain_nothing() {
    let (base, _) = serve("mid", NO_RUNS);
    let mut state = state();
    for name in ["held", "wide"] {
        state.runs.push(stored(name));
    }
    poll_once(&base, &mut state).unwrap();
    let line = &of(&state, "wide").explain;
    assert!(line.contains("insufficient unused quota for nvidia.com/gpu"), "{line}");
    assert_eq!(of(&state, "held").explain, "");
}

#[test]
fn a_run_with_no_job_keeps_what_it_had() {
    let (base, _) = serve("mid", NO_RUNS);
    let mut state = state();
    state.runs.push(StoredRun { explain: "400 refused".to_string(), ..stored("ghost") });
    poll_once(&base, &mut state).unwrap();
    assert_eq!(of(&state, "ghost").state, "pending");
    assert_eq!(of(&state, "ghost").explain, "400 refused");
}

#[test]
fn a_restart_rebuilds_the_runs_and_posts_nothing() {
    let runs = r#"{"kind":"RunList","items":[{"metadata":{"name":"good"},"spec":{"text":"run true\non 1 sim\nfor 1h\nuse busybox\nname good\ndir /scratch/kluge\n"}}]}"#;
    let (base, seen) = serve("mid", runs);
    let mut state = state();
    state.apiserver = Some(base.clone());
    poll_once(&base, &mut state).unwrap();
    let mut names: Vec<_> = state.runs.iter().map(|run| run.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["bad", "good", "held", "wide"]);
    assert_eq!(of(&state, "good").state, "succeeded");
    assert_eq!(of(&state, "held").gpus, 4);
    assert_eq!(of(&state, "wide").gpus, 8);
    let seen = seen.lock().unwrap();
    assert!(!seen.iter().any(|line| line.starts_with("POST")), "{seen:?}");
}
