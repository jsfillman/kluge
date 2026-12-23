//! E27-T1: the controller's own accounts, and a token on every request.
use kluge_check::{lex, resolve, AdmitView, FsView};
use kluge_controller::{open, poll_once, user_command, Accounts, Handle, Run, TeamStore};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

const SECRET: &str = "/api/v1/namespaces/kluge/secrets/kluge-accounts";

/// An API server with the one Secret. `None` is an API server that fails.
fn apiserver() -> (String, Arc<Mutex<Option<Value>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let secret = Arc::new(Mutex::new(Some(json!({"kind": "Secret", "metadata": {"name": "kluge-accounts"}}))));
    let held = secret.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut buf = [0u8; 65536];
            let n = stream.read(&mut buf).unwrap_or(0);
            let text = String::from_utf8_lossy(&buf[..n]).to_string();
            let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
            let line = head.lines().next().unwrap_or("");
            let mut held = held.lock().unwrap();
            let (status, answer) = match held.as_mut() {
                None => ("500 Internal Server Error", json!({})),
                Some(secret) if line.starts_with(&format!("GET {SECRET} ")) => ("200 OK", secret.clone()),
                Some(secret) if line.starts_with(&format!("PATCH {SECRET} ")) => {
                    assert!(head.contains("Content-Type: application/merge-patch+json"), "{head}");
                    let patch: Value = serde_json::from_str(body).unwrap();
                    for (key, value) in patch["data"].as_object().unwrap() {
                        if value.is_null() {
                            secret["data"].as_object_mut().unwrap().remove(key);
                        } else {
                            secret["data"][key] = value.clone();
                        }
                    }
                    ("200 OK", secret.clone())
                }
                Some(_) => ("200 OK", json!({"items": []})),
            };
            let answer = answer.to_string();
            let _ = stream.write_all(
                format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len()).as_bytes(),
            );
        }
    });
    (format!("http://{addr}"), secret)
}

fn user(base: &str, words: &str) -> (i32, String) {
    let args: Vec<String> = words.split(' ').map(str::to_string).collect();
    user_command(base, &args)
}

/// Add a user and take the token out of what was printed.
fn token(base: &str, words: &str) -> String {
    let (code, out) = user(base, words);
    assert_eq!(code, 0, "{out}");
    out.split_whitespace().find(|word| word.starts_with("kluge_")).unwrap().to_string()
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
            max_wall_secs: 3600,
        },
        nodes: Vec::new(),
        quota: 8,
        fs: FsView { root: "/scratch".to_string(), existing: vec!["/scratch".to_string()], links: Vec::new() },
    })
    .unwrap();
    let mut state = handle.state.lock().unwrap();
    state.apiserver = Some(base.to_string());
    state.accounts = Some(Accounts::default());
    drop(state);
    handle
}

fn poll(handle: &Handle, base: &str) {
    let _ = poll_once(base, &mut handle.state.lock().unwrap());
}

fn call(handle: &Handle, method: &str, path: &str, auth: Option<&str>) -> (u16, String) {
    let mut stream = TcpStream::connect(handle.addr).unwrap();
    let auth = auth.map(|value| format!("authorization: {value}\r\n")).unwrap_or_default();
    stream
        .write_all(format!("{method} {path} HTTP/1.1\r\nHost: x\r\n{auth}Content-Length: 2\r\nConnection: close\r\n\r\n{{}}").as_bytes())
        .unwrap();
    let mut out = String::new();
    stream.read_to_string(&mut out).unwrap();
    let (head, body) = out.split_once("\r\n\r\n").unwrap();
    (head.split(' ').nth(1).unwrap().parse().unwrap(), body.to_string())
}

fn whoami(handle: &Handle, token: &str) -> (u16, String) {
    call(handle, "GET", "/whoami", Some(&format!("Bearer {token}")))
}

#[test]
fn every_path_needs_a_token() {
    let (base, _) = apiserver();
    let handle = controller(&base);
    let root = std::env::temp_dir().join(format!("kluge-accounts-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    handle.state.lock().unwrap().store = Some(Arc::new(TeamStore::open(&root, 1 << 30)));
    token(&base, "add ada");
    poll(&handle, &base);
    for (method, path) in [
        ("GET", "/whoami"),
        ("GET", "/runs"),
        ("POST", "/runs"),
        ("POST", "/check"),
        ("POST", "/admit"),
        ("GET", "/pool"),
        ("GET", "/runs/1/logs"),
        ("GET", "/runs/1/outputs"),
        ("DELETE", "/runs/1"),
        ("GET", "/files"),
        ("PUT", "/files/a"),
        ("GET", "/objects"),
        ("PUT", "/chunks/00"),
        ("GET", "/nothing"),
    ] {
        for auth in [None, Some("Bearer kluge_wrong"), Some("Bearer "), Some("Basic ada")] {
            let (status, body) = call(&handle, method, path, auth);
            assert_eq!(status, 401, "{method} {path} {auth:?}: {body}");
            assert!(body.contains("auth.identity") && body.contains("kluge login"), "{body}");
        }
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_token_is_its_user() {
    let (base, _) = apiserver();
    let handle = controller(&base);
    let (ada, bo) = (token(&base, "add ada"), token(&base, "add bo"));
    assert_ne!(ada, bo);
    assert_eq!(ada.len(), "kluge_".len() + 64);
    poll(&handle, &base);
    assert_eq!(whoami(&handle, &ada), (200, r#"{"admin":false,"groups":[],"user":"ada"}"#.to_string()));
    assert_eq!(whoami(&handle, &bo), (200, r#"{"admin":false,"groups":[],"user":"bo"}"#.to_string()));
    assert_eq!(call(&handle, "GET", "/pool", Some(&format!("Bearer {ada}"))), (200, "[]".to_string()));
}

#[test]
fn nobody_is_let_in_before_the_first_read_and_a_failed_read_keeps_the_list() {
    let (base, secret) = apiserver();
    let handle = controller(&base);
    let ada = token(&base, "add ada");
    assert_eq!(whoami(&handle, &ada).0, 401);
    poll(&handle, &base);
    assert_eq!(whoami(&handle, &ada).0, 200);
    *secret.lock().unwrap() = None;
    poll(&handle, &base);
    assert_eq!(whoami(&handle, &ada).0, 200);
}

#[test]
fn the_secret_does_not_hold_the_token() {
    let (base, secret) = apiserver();
    let ada = token(&base, "add ada");
    let held = secret.lock().unwrap().clone().unwrap();
    let value = held["data"]["ada"].as_str().unwrap();
    assert!(!held.to_string().contains(&ada) && !held.to_string().contains(&ada[6..]));
    // Base64, as a Secret has to be.
    assert!(value.len() % 4 == 0 && value.bytes().all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b)), "{value}");
    let (_, list) = user(&base, "list");
    assert_eq!(list, "ada\n");
}

#[test]
fn a_new_token_stops_the_old_one_and_remove_stops_both() {
    let (base, _) = apiserver();
    let handle = controller(&base);
    let old = token(&base, "add ada");
    let (code, why) = user(&base, "add ada");
    assert_eq!(code, 1);
    assert!(why.contains("ada") && why.contains("kluge-controller user token ada"), "{why}");
    let new = token(&base, "token ada");
    poll(&handle, &base);
    assert_eq!((whoami(&handle, &old).0, whoami(&handle, &new).0), (401, 200));
    assert_eq!(user(&base, "remove ada").0, 0);
    poll(&handle, &base);
    assert_eq!(whoami(&handle, &new).0, 401);
    for words in ["remove ada", "token ada", "add Ada", "add ../x", "add", "nonsense"] {
        assert_eq!(user(&base, words).0, 1, "{words}");
    }
}

#[test]
fn with_no_provider_the_api_is_as_it_was() {
    let (base, _) = apiserver();
    let handle = controller(&base);
    handle.state.lock().unwrap().accounts = None;
    assert_eq!(call(&handle, "GET", "/runs", None), (200, "[]".to_string()));
    assert_eq!(whoami(&handle, "kluge_any"), (200, r#"{"admin":true,"groups":[],"user":"kluge"}"#.to_string()));
}
