//! E24-T16: every run has a number, and a cancel survives a restart.
use kluge_check::{lex, resolve, AdmitView, FsView, NodeFact, Spec};
use kluge_controller::{open, poll_once, Handle, Run};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

type Objects = Arc<Mutex<BTreeMap<String, Value>>>;

/// An API server that remembers what is posted, refuses a second object
/// with a name, and deletes. It starts no pod.
fn apiserver() -> (String, Objects) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let objects: Objects = Arc::default();
    let held = objects.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut raw = Vec::new();
            let mut buf = [0u8; 65536];
            let (head, body) = loop {
                let n = stream.read(&mut buf).unwrap_or(0);
                raw.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&raw).to_string();
                let Some((head, body)) = text.split_once("\r\n\r\n") else { continue };
                let want = head
                    .lines()
                    .find_map(|line| line.strip_prefix("Content-Length: "))
                    .map_or(0, |size| size.trim().parse::<usize>().unwrap());
                if body.len() >= want {
                    break (head.to_string(), body.to_string());
                }
            };
            let mut words = head.split_whitespace();
            let (method, path) = (words.next().unwrap(), words.next().unwrap());
            let path = path.split('?').next().unwrap().to_string();
            let mut objects = held.lock().unwrap();
            let (status, answer) = match method {
                "POST" => {
                    let object = read_yaml(&body);
                    let key = format!("{path}/{}", object["metadata"]["name"].as_str().unwrap());
                    if objects.contains_key(&key) {
                        ("409 Conflict", json!({"code": 409}))
                    } else {
                        objects.insert(key, object);
                        ("201 Created", json!({}))
                    }
                }
                "DELETE" => match objects.remove(&path) {
                    Some(_) => ("200 OK", json!({})),
                    None => ("404 Not Found", json!({"code": 404})),
                },
                _ => match objects.get(&path) {
                    Some(object) => ("200 OK", object.clone()),
                    None => {
                        let kind = match path.rsplit('/').next().unwrap() {
                            "nodes" => "NodeList",
                            "pods" => "PodList",
                            "runs" => "RunList",
                            "jobs" => "JobList",
                            "jobsets" => "JobSetList",
                            "workloads" => "WorkloadList",
                            "configmaps" => "ConfigMapList",
                            _ => "",
                        };
                        let start = format!("{path}/");
                        let items: Vec<_> = objects
                            .iter()
                            .filter(|(key, _)| key.starts_with(&start))
                            .map(|(_, object)| object.clone())
                            .collect();
                        if kind.is_empty() {
                            ("404 Not Found", json!({"code": 404}))
                        } else {
                            ("200 OK", json!({"kind": kind, "items": items}))
                        }
                    }
                },
            };
            let answer = answer.to_string();
            let _ = stream.write_all(
                format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len()).as_bytes(),
            );
        }
    });
    for name in ["w1", "w2"] {
        objects.lock().unwrap().insert(
            format!("/api/v1/nodes/{name}"),
            json!({"metadata": {"name": name, "labels": {"kluge.dev/gpu": "sim"}},
                "spec": {"taints": [{"key": "kluge.dev/pool", "value": "reserved", "effect": "NoSchedule"}]},
                "status": {"allocatable": {"nvidia.com/gpu": "4"}}}),
        );
    }
    (format!("http://{addr}"), objects)
}

/// JSON as it is, or the name and the labels out of the rendered YAML.
fn read_yaml(body: &str) -> Value {
    if let Ok(value) = serde_json::from_str(body) {
        return value;
    }
    let mut name = None;
    let mut labels = serde_json::Map::new();
    for line in body.lines() {
        if let (None, Some(found)) = (&name, line.strip_prefix("  name: ")) {
            name = Some(found.to_string());
        }
        if let Some((key, value)) = line.strip_prefix("    kluge.dev/").and_then(|rest| rest.split_once(": ")) {
            labels.insert(format!("kluge.dev/{key}"), json!(value.trim_matches('"')));
        }
    }
    json!({"metadata": {"name": name.unwrap(), "labels": labels}, "text": body})
}

fn context(root: &str, existing: &[&str]) -> Run {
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
        nodes: (0..2).map(|_| NodeFact { kind: "sim".to_string(), gpus: 4, healthy: true, free: true }).collect(),
        quota: 8,
        fs: FsView {
            root: root.to_string(),
            existing: existing.iter().map(|item| item.to_string()).collect(),
            links: Vec::new(),
        },
    }
}

fn controller(base: &str) -> Handle {
    let handle = open(context("/scratch/kluge", &["/scratch/kluge"])).unwrap();
    handle.state.lock().unwrap().apiserver = Some(base.to_string());
    handle
}

fn poll(handle: &Handle, base: &str) {
    poll_once(base, &mut handle.state.lock().unwrap()).unwrap();
}

fn sentence(name: &str, dir: &str) -> String {
    format!("run sleep 600\non 1 sim\nfor 1h\nuse busybox:1\nname {name}\ndir {dir}\n")
}

fn spec(text: &str) -> Spec {
    resolve(&[], &lex(text).unwrap(), &[]).unwrap()
}

fn call(handle: &Handle, method: &str, path: &str, body: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(handle.addr).unwrap();
    let raw = format!(
        "{method} {path} HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(raw.as_bytes()).unwrap();
    let mut out = String::new();
    stream.read_to_string(&mut out).unwrap();
    let (head, body) = out.split_once("\r\n\r\n").unwrap();
    (head.split(' ').nth(1).unwrap().parse().unwrap(), body.to_string())
}

fn submit(handle: &Handle, name: &str) -> Value {
    let body = serde_json::to_string(&spec(&sentence(name, "/scratch/kluge"))).unwrap();
    let (status, answer) = call(handle, "POST", "/runs", &body);
    assert_eq!(status, 200, "{answer}");
    serde_json::from_str(&answer).unwrap()
}

/// Each row as `name number state`.
fn rows(handle: &Handle) -> Vec<String> {
    let (_, body) = call(handle, "GET", "/runs", "");
    serde_json::from_str::<Vec<Value>>(&body)
        .unwrap()
        .iter()
        .map(|row| format!("{} {} {}", row["name"].as_str().unwrap(), row["number"], row["state"].as_str().unwrap()))
        .collect()
}

const JOBS: &str = "/apis/batch/v1/namespaces/kluge/jobs/";

fn jobs(objects: &Objects) -> Vec<String> {
    objects.lock().unwrap().keys().filter_map(|key| key.strip_prefix(JOBS)).map(str::to_string).collect()
}

fn finish(objects: &Objects, job: &str) {
    objects.lock().unwrap().get_mut(&format!("{JOBS}{job}")).unwrap()["status"] =
        json!({"conditions": [{"type": "Complete", "status": "True"}]});
}

#[test]
fn the_same_name_twice_is_two_runs() {
    let (base, objects) = apiserver();
    let handle = controller(&base);
    assert_eq!(submit(&handle, "train"), json!({"name": "train", "number": 1, "also": []}));
    assert_eq!(submit(&handle, "train"), json!({"name": "train", "number": 2, "also": [1]}));
    assert_eq!(jobs(&objects), ["train-1", "train-2"]);
    assert_eq!(rows(&handle), ["train 1 pending", "train 2 pending"]);
}

#[test]
fn the_pod_sees_the_number_as_the_job_id() {
    let (base, objects) = apiserver();
    let handle = controller(&base);
    submit(&handle, "other");
    let long = "a".repeat(60);
    let mut wide = spec(&sentence(&long, "/scratch/kluge"));
    wide.across = 2;
    wide.script = Some("srun hostname".to_string());
    wide.stdout = Some("out/%x-%j.out".to_string());
    let (status, answer) = call(&handle, "POST", "/runs", &serde_json::to_string(&wide).unwrap());
    assert_eq!(status, 200, "{answer}");
    let object = format!("{}-2", "a".repeat(40));
    let objects = objects.lock().unwrap();
    let jobset = objects[&format!("/apis/jobset.x-k8s.io/v1alpha2/namespaces/kluge/jobsets/{object}")]["text"].as_str().unwrap();
    for (key, value) in [
        ("SLURM_JOB_ID", "2".to_string()),
        ("SLURM_JOB_NAME", long.clone()),
        ("KLUGE_STDOUT", format!("out/{long}-2.out")),
        ("MASTER_ADDR", format!("{object}-workers-0-0.{object}")),
    ] {
        let found = jobset.split(&format!("- name: {key}\n")).nth(1).unwrap().lines().next().unwrap();
        assert_eq!(found.trim(), format!("value: \"{value}\""), "{key}");
    }
    // The pod that waits for `srun` looks under the number, not the name.
    let files = objects[&format!("/api/v1/namespaces/kluge/configmaps/{object}-kluge")]["text"].as_str().unwrap();
    assert!(files.contains(".kluge/${SLURM_JOB_ID}"), "{files}");
}

#[test]
fn a_finished_run_is_not_in_also() {
    let (base, objects) = apiserver();
    let handle = controller(&base);
    submit(&handle, "train");
    finish(&objects, "train-1");
    poll(&handle, &base);
    assert_eq!(submit(&handle, "train")["also"], json!([]));
}

#[test]
fn a_name_is_its_latest_run_and_a_number_is_that_run() {
    let (base, _) = apiserver();
    let handle = controller(&base);
    submit(&handle, "train");
    submit(&handle, "other");
    submit(&handle, "train");
    for (token, pod) in [("train", "pod/train-3"), ("1", "pod/train-1"), ("2", "pod/other-2")] {
        assert_eq!(call(&handle, "GET", &format!("/runs/{token}/attach"), ""), (200, pod.to_string()));
    }
    assert_eq!(call(&handle, "GET", "/runs/4/attach", "").0, 404);
}

#[test]
fn cancel_by_a_name_two_runs_have_cancels_neither() {
    let (base, objects) = apiserver();
    let handle = controller(&base);
    submit(&handle, "train");
    submit(&handle, "train");
    let (status, why) = call(&handle, "DELETE", "/runs/train", "");
    assert_eq!(status, 409, "{why}");
    assert!(why.contains("train #1") && why.contains("train #2"), "{why}");
    assert_eq!(jobs(&objects).len(), 2);
    assert_eq!(call(&handle, "DELETE", "/runs/1", ""), (200, "train #1".to_string()));
    assert_eq!(jobs(&objects), ["train-2"]);
    // One is left, so the name is enough.
    assert_eq!(call(&handle, "DELETE", "/runs/train", ""), (200, "train #2".to_string()));
    assert_eq!(rows(&handle), ["train 1 cancelled", "train 2 cancelled"]);
}

#[test]
fn a_finished_run_is_not_cancelled() {
    let (base, objects) = apiserver();
    let handle = controller(&base);
    submit(&handle, "train");
    finish(&objects, "train-1");
    poll(&handle, &base);
    for token in ["1", "train"] {
        let (status, why) = call(&handle, "DELETE", &format!("/runs/{token}"), "");
        assert_eq!(status, 400, "{why}");
        assert!(why.contains("succeeded"), "{why}");
    }
    assert_eq!(jobs(&objects), ["train-1"]);
    assert_eq!(rows(&handle), ["train 1 succeeded"]);
    assert_eq!(call(&handle, "DELETE", "/runs/nope", "").0, 404);
}

#[test]
fn a_restart_remembers_the_runs_the_cancels_and_the_numbers() {
    let (base, objects) = apiserver();
    let first = controller(&base);
    for name in ["train", "big", "train"] {
        submit(&first, name);
    }
    finish(&objects, "train-1");
    call(&first, "DELETE", "/runs/3", "");
    let second = controller(&base);
    poll(&second, &base);
    assert_eq!(rows(&second), ["train 1 succeeded", "big 2 pending", "train 3 cancelled"]);
    let row = call(&second, "GET", "/runs", "").1;
    assert!(row.contains(r#""for":3600"#), "{row}");
    assert_eq!(submit(&second, "train")["number"], 4);
    // A submit that comes before the first poll gets a new number too.
    let third = controller(&base);
    assert_eq!(submit(&third, "train")["number"], 5);
    poll(&third, &base);
    assert_eq!(rows(&third).len(), 5);
}

#[test]
fn a_cancelled_run_object_is_not_posted_again_after_a_restart() {
    let (base, objects) = apiserver();
    let key = "/apis/kluge.dev/v1/namespaces/kluge/runs/mine".to_string();
    let object = |uid: &str| {
        json!({"metadata": {"name": "mine", "uid": uid}, "spec": {"text": sentence("applied", "/scratch/kluge")}})
    };
    objects.lock().unwrap().insert(key.clone(), object("a"));
    let first = controller(&base);
    poll(&first, &base);
    poll(&first, &base);
    assert_eq!(jobs(&objects), ["applied-1"]);
    assert_eq!(call(&first, "DELETE", "/runs/applied", "").0, 200);
    poll(&first, &base);
    let second = controller(&base);
    poll(&second, &base);
    assert!(jobs(&objects).is_empty(), "{:?}", jobs(&objects));
    assert_eq!(rows(&second), ["applied 1 cancelled"]);
    // Deleted and applied again, it is a new object and a new run.
    objects.lock().unwrap().insert(key, object("b"));
    poll(&second, &base);
    assert_eq!(jobs(&objects), ["applied-2"]);
}

#[test]
fn the_count_goes_on_over_the_same_files() {
    let root = std::env::temp_dir().join(format!("kluge-numbers-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let dir = root.to_str().unwrap();
    for number in 1..=2 {
        // A new cluster each time, with the team's old files.
        let (base, _) = apiserver();
        let handle = open(context(dir, &[])).unwrap();
        handle.state.lock().unwrap().apiserver = Some(base);
        let (status, answer) = call(&handle, "POST", "/runs", &serde_json::to_string(&spec(&sentence("train", dir))).unwrap());
        assert_eq!(status, 200, "{answer}");
        assert!(answer.contains(&format!("\"number\":{number}")), "{answer}");
    }
    let _ = std::fs::remove_dir_all(root);
}
