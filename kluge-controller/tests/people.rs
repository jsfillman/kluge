//! E27-T3: the ids on the accounts, and the pod each caller gets.
use kluge_check::{lex, resolve, AdmitView, FsView};
use kluge_controller::{open, poll_once, user_command, Accounts, Handle, Run};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

type Objects = Arc<Mutex<BTreeMap<String, Value>>>;

const SECRET: &str = "/api/v1/namespaces/kluge/secrets/kluge-accounts";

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
                "PATCH" => {
                    let patch: Value = serde_json::from_str(&body).unwrap();
                    let secret = objects.get_mut(&path).unwrap();
                    let now = secret["metadata"]["resourceVersion"].as_str().unwrap_or("1").parse::<u64>().unwrap();
                    let stale = patch["metadata"]["resourceVersion"].as_str().is_some_and(|had| had != now.to_string());
                    if stale {
                        let _ = stream.write_all(b"HTTP/1.1 409 Conflict\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
                        continue;
                    }
                    secret["metadata"]["resourceVersion"] = json!((now + 1).to_string());
                    for (key, value) in patch["data"].as_object().unwrap() {
                        secret["data"][key] = value.clone();
                    }
                    ("200 OK", json!({}))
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
    objects.lock().unwrap().insert(SECRET.to_string(), json!({"kind": "Secret", "metadata": {"name": "kluge-accounts", "resourceVersion": "1"}}));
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

/// A cluster with four people: ada and bo are in vision, cy is in nlp, and
/// eve is an admin.
struct Lab {
    base: String,
    objects: Objects,
    handle: Handle,
    tokens: BTreeMap<&'static str, String>,
}

fn controller(base: &str) -> Handle {
    let handle = open(Run {
        spec: resolve(&[], &lex("run t\nfor 1h\n").unwrap(), &[]).unwrap(),
        view: AdmitView {
            allow: vec![String::new()],
            require_digest: false,
            pull_ok: true,
            teams: Vec::new(),
            caller: Some("kluge".to_string()),
            max_wall_secs: 8 * 3600,
        },
        nodes: Vec::new(),
        quota: 64,
        fs: FsView { root: "/scratch".to_string(), existing: vec!["/scratch".to_string()], links: Vec::new() },
    })
    .unwrap();
    {
        let mut state = handle.state.lock().unwrap();
        state.apiserver = Some(base.to_string());
        state.accounts = Some(Accounts::default());
        poll_once(base, &mut state).unwrap();
    }
    handle
}

fn admin(base: &str, words: &str) -> (i32, String) {
    user_command(base, &words.split(' ').map(str::to_string).collect::<Vec<_>>())
}

fn lab() -> Lab {
    let (base, objects) = apiserver();
    let mut tokens = BTreeMap::new();
    for (name, words) in [
        ("ada", "add ada --group vision"),
        ("bo", "add bo --group vision --group speech"),
        ("cy", "add cy --group nlp"),
        ("eve", "add eve --admin"),
    ] {
        let (code, out) = admin(&base, words);
        assert_eq!(code, 0, "{out}");
        tokens.insert(name, out.split_whitespace().next().unwrap().to_string());
    }
    let handle = controller(&base);
    Lab { base, objects, handle, tokens }
}

impl Lab {
    fn call(&self, who: &str, method: &str, path: &str, body: &str) -> (u16, String) {
        let mut stream = TcpStream::connect(self.handle.addr).unwrap();
        let raw = format!(
            "{method} {path} HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.tokens[who],
            body.len()
        );
        stream.write_all(raw.as_bytes()).unwrap();
        let mut out = String::new();
        stream.read_to_string(&mut out).unwrap();
        let (head, body) = out.split_once("\r\n\r\n").unwrap();
        (head.split(' ').nth(1).unwrap().parse().unwrap(), body.to_string())
    }

    fn post(&self, who: &str, path: &str, name: &str, more: &str) -> (u16, String) {
        let text = format!("run sleep 600\non 1 sim\nfor 1h\nuse busybox:1\nname {name}\ndir /scratch\n{more}");
        let spec = resolve(&[], &lex(&text).unwrap(), &[]).unwrap();
        self.call(who, "POST", path, &serde_json::to_string(&spec).unwrap())
    }

    fn submit(&self, who: &str, name: &str, more: &str) -> Value {
        let (status, body) = self.post(who, "/runs", name, more);
        assert_eq!(status, 200, "{body}");
        serde_json::from_str(&body).unwrap()
    }

    fn rows(&self, who: &str) -> Vec<Value> {
        serde_json::from_str(&self.call(who, "GET", "/runs", "").1).unwrap()
    }

    fn status(&self, who: &str, method: &str, path: &str) -> u16 {
        self.call(who, method, path, "").0
    }
}

impl Lab {
    fn poll(&self) {
        poll_once(&self.base, &mut self.handle.state.lock().unwrap()).unwrap();
    }

    fn job(&self, name: &str) -> String {
        self.objects.lock().unwrap()[&format!("/apis/batch/v1/namespaces/kluge/jobs/{name}")]["text"].as_str().unwrap().to_string()
    }

    fn held(&self) -> String {
        self.objects.lock().unwrap()[SECRET]["data"].to_string()
    }
}

fn line(yaml: &str, key: &str) -> String {
    yaml.lines().find_map(|line| line.trim().strip_prefix(&format!("{key}: "))).unwrap_or("none").to_string()
}

#[test]
fn each_user_and_group_has_an_id_and_keeps_it() {
    let lab = lab();
    lab.submit("ada", "a", "");
    lab.submit("bo", "b", "");
    let (ada, bo) = (lab.job("a-1"), lab.job("b-2"));
    assert_eq!((line(&ada, "runAsUser"), line(&ada, "runAsGroup")), ("20001".to_string(), "20001".to_string()));
    assert_eq!((line(&bo, "runAsUser"), line(&bo, "runAsGroup")), ("20002".to_string(), "20002".to_string()));
    // Settled: another poll writes nothing.
    let held = lab.held();
    lab.poll();
    assert_eq!(lab.held(), held);
    let vision = line(&ada, "supplementalGroups");
    assert_eq!(admin(&lab.base, "set ada --group nlp --group vision").0, 0);
    lab.poll();
    lab.submit("ada", "a", "");
    assert_eq!(line(&lab.job("a-3"), "runAsUser"), "20001");
    assert_ne!(line(&lab.job("a-3"), "supplementalGroups"), vision);
}

#[test]
fn a_removed_users_id_is_not_given_to_anyone_else() {
    let mut lab = lab();
    assert_eq!(admin(&lab.base, "remove ada").0, 0);
    assert!(!admin(&lab.base, "list").1.contains("ada"));
    for name in ["dee", "ada"] {
        let (code, out) = admin(&lab.base, &format!("add {name}"));
        assert_eq!(code, 0, "{out}");
        lab.tokens.insert(if name == "dee" { "dee" } else { "ada" }, out.split_whitespace().next().unwrap().to_string());
        lab.poll();
    }
    lab.submit("dee", "d", "");
    lab.submit("ada", "a", "");
    assert_eq!(line(&lab.job("d-1"), "runAsUser"), "20005");
    assert_eq!(line(&lab.job("a-2"), "runAsUser"), "20001");
}

#[test]
fn a_shared_run_has_the_gid_of_its_groups() {
    let lab = lab();
    let gid = |yaml: &str| line(yaml, "runAsGroup").parse::<u32>().unwrap();
    let carried = |yaml: &str| -> Vec<u32> { serde_json::from_str(&line(yaml, "supplementalGroups")).unwrap() };
    lab.submit("bo", "one", "group vision\n");
    lab.submit("bo", "two", "group vision speech\n");
    lab.submit("bo", "two", "group speech vision\n");
    let (vision, both) = (gid(&lab.job("one-1")), gid(&lab.job("two-2")));
    assert!(vision > 30000 && both > 30000 && vision != both);
    assert_eq!(gid(&lab.job("two-3")), both, "the order does not matter");
    // ada is in vision, and so carries both. cy is in neither.
    lab.submit("ada", "a", "");
    lab.submit("cy", "c", "");
    let (ada, cy) = (carried(&lab.job("a-4")), carried(&lab.job("c-5")));
    assert!(ada.contains(&vision) && ada.contains(&both), "{ada:?}");
    assert!(!cy.contains(&vision) && !cy.contains(&both), "{cy:?}");
    // The gids are the same after a restart.
    let again = Lab { handle: controller(&lab.base), base: lab.base, objects: lab.objects, tokens: lab.tokens };
    again.submit("bo", "two", "group vision speech\n");
    assert_eq!(gid(&again.job("two-6")), both);
}

#[test]
fn nobodys_run_is_nobody() {
    let lab = lab();
    let text = "run t\non 1 sim\nfor 1h\nuse busybox:1\nname applied\ndir /scratch\n";
    lab.objects.lock().unwrap().insert(
        "/apis/kluge.dev/v1/namespaces/kluge/runs/a".to_string(),
        json!({"metadata": {"name": "a", "uid": "u"}, "spec": {"text": text}}),
    );
    lab.poll();
    let job = lab.job("applied-1");
    assert_eq!((line(&job, "runAsUser"), line(&job, "supplementalGroups")), ("65534".to_string(), "[]".to_string()));
}
