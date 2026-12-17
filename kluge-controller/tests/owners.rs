//! E27-T2: who may read a run, and who may cancel it.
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
    objects.lock().unwrap().insert(SECRET.to_string(), json!({"kind": "Secret", "metadata": {"name": "kluge-accounts"}}));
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

#[test]
fn a_stranger_sees_the_stats_of_a_private_run_and_nothing_else() {
    let lab = lab();
    lab.submit("ada", "secret", "");
    for who in ["bo", "cy"] {
        let row = &lab.rows(who)[0];
        assert_eq!(
            (row["name"].as_str(), row["owner"].as_str(), row["explain"].as_str(), &row["mine"]),
            (Some(""), Some(""), Some(""), &json!(false)),
            "{who}: {row}"
        );
        assert_eq!((&row["number"], &row["state"], &row["gpus"], &row["for"]), (&json!(1), &json!("pending"), &json!(1), &json!(3600)));
        for token in ["1", "secret"] {
            for path in ["logs", "explain", "attach", "outputs"] {
                assert_eq!(lab.call(who, "GET", &format!("/runs/{token}/{path}"), "").0, 404, "{who} {token} {path}");
            }
            let refused = lab.call(who, "DELETE", &format!("/runs/{token}"), "");
            assert_eq!(refused.0, 404, "{refused:?}");
            // Word for word what a run that does not exist says.
            assert_eq!(refused.1, lab.call(who, "DELETE", "/runs/99", "").1.replace("99", token));
            assert!(!refused.1.contains("ada"), "{}", refused.1);
        }
    }
    let row = &lab.rows("ada")[0];
    assert_eq!((&row["name"], &row["owner"], &row["mine"]), (&json!("secret"), &json!("ada"), &json!(true)));
}

#[test]
fn a_group_reads_a_shared_run_and_does_not_cancel_it() {
    let lab = lab();
    lab.submit("ada", "shared", "group vision\n");
    let row = &lab.rows("bo")[0];
    assert_eq!((&row["name"], &row["owner"], &row["mine"]), (&json!("shared"), &json!("ada"), &json!(false)));
    for path in ["logs", "explain", "attach"] {
        assert_eq!(lab.status("bo", "GET", &format!("/runs/shared/{path}")), 200, "{path}");
        assert_eq!(lab.status("cy", "GET", &format!("/runs/shared/{path}")), 404, "{path}");
    }
    let (status, why) = lab.call("bo", "DELETE", "/runs/shared", "");
    assert_eq!(status, 403, "{why}");
    assert!(why.contains("shared #1") && why.contains("ada"), "{why}");
    assert_eq!(lab.rows("ada")[0]["state"], "pending");
    assert_eq!(lab.status("ada", "DELETE", "/runs/shared"), 200);
}

#[test]
fn an_admin_reads_and_cancels_everything() {
    let lab = lab();
    lab.submit("ada", "secret", "");
    assert_eq!(lab.rows("eve")[0]["owner"], "ada");
    assert_eq!(lab.status("eve", "GET", "/runs/secret/logs"), 200);
    assert_eq!(lab.status("eve", "DELETE", "/runs/secret"), 200);
    assert_eq!(lab.rows("ada")[0]["state"], "cancelled");
}

#[test]
fn a_name_is_the_callers_own_run_first() {
    let lab = lab();
    lab.submit("bo", "train", "group vision\n");
    assert_eq!(lab.call("ada", "GET", "/runs/train/attach", "").1, "pod/train-1");
    // bo's run with the name is not ada's to be told about.
    assert_eq!(lab.submit("ada", "train", "")["also"], json!([]));
    lab.submit("bo", "train", "group vision\n");
    assert_eq!(lab.call("ada", "GET", "/runs/train/attach", "").1, "pod/train-2");
    // Two of bo's are unfinished, and the name is still enough for ada.
    assert_eq!(lab.call("ada", "DELETE", "/runs/train", ""), (200, "train #2".to_string()));
}

#[test]
fn a_run_names_only_groups_its_owner_is_in() {
    let lab = lab();
    for path in ["/check", "/runs"] {
        for (more, code) in [("group vision nlp\n", "auth.group"), ("group nope\n", "auth.group"), ("team nlp\n", "auth.team")] {
            let (_, body) = lab.post("ada", path, "x", more);
            assert!(body.contains(code), "{path} {more}: {body}");
        }
    }
    assert!(lab.rows("ada").is_empty());
    lab.submit("ada", "x", "team vision\n");
    lab.submit("bo", "x", "group vision speech\n");
    lab.submit("eve", "x", "group nlp\nteam speech\n");
}

#[test]
fn a_restart_remembers_the_owner_and_the_groups() {
    let mut lab = lab();
    lab.submit("ada", "secret", "");
    lab.submit("ada", "shared", "group vision\n");
    lab.handle = controller(&lab.base);
    let names = |who: &str| -> Vec<String> {
        lab.rows(who).iter().map(|row| row["name"].as_str().unwrap().to_string()).collect()
    };
    assert_eq!(names("ada"), ["secret", "shared"]);
    assert_eq!(names("bo"), ["", "shared"]);
    assert_eq!(names("cy"), ["", ""]);
    assert_eq!(lab.rows("ada")[0]["mine"], true);
}

#[test]
fn a_run_object_belongs_to_nobody() {
    let lab = lab();
    let text = "run t\non 1 sim\nfor 1h\nuse busybox:1\nname applied\ndir /scratch\n";
    lab.objects.lock().unwrap().insert(
        "/apis/kluge.dev/v1/namespaces/kluge/runs/a".to_string(),
        json!({"metadata": {"name": "a", "uid": "u"}, "spec": {"text": text}}),
    );
    poll_once(&lab.base, &mut lab.handle.state.lock().unwrap()).unwrap();
    assert_eq!(lab.rows("ada")[0]["name"], "");
    assert_eq!(lab.rows("eve")[0]["name"], "applied");
    assert_eq!(lab.status("ada", "DELETE", "/runs/applied"), 404);
}

#[test]
fn accounts_carry_groups_and_the_admin_mark() {
    let lab = lab();
    assert_eq!(admin(&lab.base, "list").1, "ada vision\nbo speech vision\ncy nlp\neve admin\n");
    let (_, who) = lab.call("bo", "GET", "/whoami", "");
    assert_eq!(serde_json::from_str::<Value>(&who).unwrap(), json!({"user": "bo", "groups": ["speech", "vision"], "admin": false}));
    assert_eq!(admin(&lab.base, "set ada --group nlp --admin").0, 0);
    assert_eq!(admin(&lab.base, "token cy").0, 0);
    assert_eq!(admin(&lab.base, "list").1, "ada admin nlp\nbo speech vision\ncy nlp\neve admin\n");
    for words in ["set zed --admin", "set ada --group Bad", "set ada --group", "add dee --sudo", "token ada --admin"] {
        assert_eq!(admin(&lab.base, words).0, 1, "{words}");
    }
    poll_once(&lab.base, &mut lab.handle.state.lock().unwrap()).unwrap();
    let (_, who) = lab.call("ada", "GET", "/whoami", "");
    assert!(who.contains(r#""admin":true"#), "the token is the same one: {who}");
}
