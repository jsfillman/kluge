//! E29-T1: passwords, and the session cookie a browser holds.
use kluge_check::{lex, resolve, AdmitView, FsView};
use kluge_controller::{open, password_command, poll_once, user_command, Accounts, Handle, Run};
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

/// A request with any headers and a body. The status, the head, and the body.
fn send(handle: &Handle, method: &str, path: &str, headers: &[&str], body: &str) -> (u16, String, String) {
    let mut stream = TcpStream::connect(handle.addr).unwrap();
    let extra: String = headers.iter().map(|header| format!("{header}\r\n")).collect();
    stream
        .write_all(
            format!("{method} {path} HTTP/1.1\r\nHost: x\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                .as_bytes(),
        )
        .unwrap();
    let mut out = String::new();
    stream.read_to_string(&mut out).unwrap();
    let (head, body) = out.split_once("\r\n\r\n").unwrap();
    (head.split(' ').nth(1).unwrap().parse().unwrap(), head.to_string(), body.to_string())
}

fn set_password(base: &str, name: &str, password: &str) -> (i32, String) {
    password_command(base, name, &mut format!("{password}\n").as_bytes())
}

fn login(handle: &Handle, user: &str, password: &str) -> (u16, String, String) {
    send(handle, "POST", "/login", &[], &json!({"user": user, "password": password}).to_string())
}

/// The cookie header a browser would send back, from a login's answer.
fn cookie_of(head: &str) -> String {
    let line = head.lines().find(|line| line.to_ascii_lowercase().starts_with("set-cookie:")).expect("a cookie");
    let pair = line.split_once(':').unwrap().1.trim().split(';').next().unwrap().to_string();
    format!("Cookie: {pair}")
}

const GOOD: &str = "correct horse battery";

/// ada with a password, signed in. The controller and ada's cookie.
fn signed_in(base: &str) -> (Handle, String) {
    let handle = controller(base);
    token(base, "add ada");
    assert_eq!(set_password(base, "ada", GOOD).0, 0);
    poll(&handle, base);
    let (status, head, body) = login(&handle, "ada", GOOD);
    assert_eq!(status, 200, "{body}");
    (handle, cookie_of(&head))
}

#[test]
fn a_password_is_set_for_a_user_who_exists_and_kept_only_as_a_hash() {
    let (base, secret) = apiserver();
    token(&base, "add ada");
    let (code, why) = set_password(&base, "bo", GOOD);
    assert_eq!(code, 1, "{why}");
    assert!(why.contains("bo is not a user"), "{why}");
    for bad in ["short", &"x".repeat(129), ""] {
        let (code, why) = set_password(&base, "ada", bad);
        assert_eq!(code, 1, "{bad}: {why}");
        assert!(why.contains("12 to 128"), "{why}");
    }
    assert_eq!(set_password(&base, "ada", &"x".repeat(128)).0, 0);
    let (code, out) = set_password(&base, "ada", GOOD);
    assert_eq!(code, 0, "{out}");
    assert!(!out.contains(GOOD), "{out}");
    let held = secret.lock().unwrap().clone().unwrap();
    let value = held["data"]["ada"].as_str().unwrap();
    let account: Value = serde_json::from_slice(&base64_decode(value)).unwrap();
    let hash = account["password"].as_str().unwrap();
    assert!(hash.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"), "{hash}");
    assert!(!held.to_string().contains(GOOD));
    // The usage names it.
    let (_, usage) = user(&base, "nonsense");
    assert!(usage.contains("kluge-controller user password NAME"), "{usage}");
}

#[test]
fn login_answers_a_right_pair_with_a_cookie_and_any_wrong_one_the_same() {
    let (base, _) = apiserver();
    let handle = controller(&base);
    token(&base, "add ada");
    set_password(&base, "ada", GOOD);
    poll(&handle, &base);
    let wrong = login(&handle, "ada", "not the password");
    let nobody = login(&handle, "nobody", GOOD);
    assert_eq!((wrong.0, wrong.2.as_str()), (401, "auth.login: wrong user or password"));
    assert_eq!((nobody.0, nobody.2.as_str()), (401, "auth.login: wrong user or password"));
    assert_eq!(send(&handle, "POST", "/login", &[], "not json").0, 401);
    let (status, head, body) = login(&handle, "ada", GOOD);
    assert_eq!((status, body.as_str()), (200, r#"{"admin":false,"groups":[],"user":"ada"}"#));
    let line = head.lines().find(|line| line.to_ascii_lowercase().starts_with("set-cookie:")).unwrap();
    let value = line.split_once(':').unwrap().1.trim();
    let (pair, attributes) = value.split_once(';').unwrap();
    let id = pair.strip_prefix("kluge_session=").unwrap();
    assert!(id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()), "{id}");
    assert_eq!(attributes.trim(), "HttpOnly; SameSite=Strict; Path=/; Max-Age=43200");
    // A user with no password cannot log in with an empty one.
    token(&base, "add bo");
    poll(&handle, &base);
    assert_eq!(login(&handle, "bo", "").0, 401);
}

#[test]
fn the_cookie_is_its_user_and_a_token_comes_first() {
    let (base, _) = apiserver();
    let (handle, cookie) = signed_in(&base);
    assert_eq!(send(&handle, "GET", "/whoami", &[&cookie], "").2, r#"{"admin":false,"groups":[],"user":"ada"}"#);
    assert_eq!(send(&handle, "GET", "/runs", &[&cookie], "").0, 200);
    assert_eq!(send(&handle, "GET", "/whoami", &["Cookie: kluge_session=00"], "").0, 401);
    assert_eq!(send(&handle, "GET", "/whoami", &["Cookie: other=1; kluge_session=nope"], "").0, 401);
    let bo = token(&base, "add bo");
    poll(&handle, &base);
    let both = send(&handle, "GET", "/whoami", &[&cookie, &format!("Authorization: Bearer {bo}")], "");
    assert_eq!(both.2, r#"{"admin":false,"groups":[],"user":"bo"}"#);
}

#[test]
fn a_change_by_cookie_needs_the_header() {
    let (base, _) = apiserver();
    let (handle, cookie) = signed_in(&base);
    for (method, path) in [("DELETE", "/runs/nothing"), ("POST", "/check"), ("POST", "/runs"), ("PUT", "/files/a"), ("POST", "/logout")] {
        let (status, _, body) = send(&handle, method, path, &[&cookie], "{}");
        assert_eq!((status, body.as_str()), (403, "auth.session: send X-Kluge: 1"), "{method} {path}");
    }
    let (status, _, _) = send(&handle, "DELETE", "/runs/nothing", &[&cookie, "X-Kluge: 1"], "");
    assert_eq!(status, 404);
    assert_eq!(send(&handle, "POST", "/check", &[&cookie, "X-Kluge: 1"], r#"{"text":"run t\n"}"#).0, 200);
    // A token needs no header.
    let ada = token(&base, "token ada");
    poll(&handle, &base);
    assert_eq!(send(&handle, "DELETE", "/runs/nothing", &[&format!("Authorization: Bearer {ada}")], "").0, 404);
}

#[test]
fn five_wrong_passwords_lock_that_name() {
    let (base, _) = apiserver();
    let (handle, _) = signed_in(&base);
    token(&base, "add bo");
    set_password(&base, "bo", GOOD);
    poll(&handle, &base);
    for _ in 0..5 {
        assert_eq!(login(&handle, "ada", "wrong wrong wrong").0, 401);
    }
    let (status, _, body) = login(&handle, "ada", GOOD);
    assert_eq!((status, body.as_str()), (429, "auth.login: too many tries, wait 15 minutes"));
    assert_eq!(login(&handle, "bo", GOOD).0, 200);
    // A name that is not a user is counted the same, so a lockout says nothing.
    for _ in 0..5 {
        login(&handle, "nobody", "wrong wrong wrong");
    }
    assert_eq!(login(&handle, "nobody", GOOD).0, 429);
}

#[test]
fn logout_ends_the_session() {
    let (base, _) = apiserver();
    let (handle, cookie) = signed_in(&base);
    let (status, head, _) = send(&handle, "POST", "/logout", &[&cookie, "X-Kluge: 1"], "");
    assert_eq!(status, 200);
    assert!(head.contains("Set-Cookie: kluge_session=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0"), "{head}");
    assert_eq!(send(&handle, "GET", "/whoami", &[&cookie], "").0, 401);
}

#[test]
fn a_session_ends_when_its_user_is_removed_or_the_password_changes() {
    let (base, _) = apiserver();
    let (handle, cookie) = signed_in(&base);
    set_password(&base, "ada", "another long password");
    poll(&handle, &base);
    assert_eq!(send(&handle, "GET", "/whoami", &[&cookie], "").0, 401);
    let (_, head, _) = login(&handle, "ada", "another long password");
    let cookie = cookie_of(&head);
    assert_eq!(send(&handle, "GET", "/whoami", &[&cookie], "").0, 200);
    user(&base, "remove ada");
    poll(&handle, &base);
    assert_eq!(send(&handle, "GET", "/whoami", &[&cookie], "").0, 401);
    assert_eq!(login(&handle, "ada", "another long password").0, 401);
}

fn base64_decode(text: &str) -> Vec<u8> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let (mut bits, mut count) = (0u32, 0);
    for byte in text.bytes().filter(|byte| *byte != b'=') {
        bits = (bits << 6) | ALPHABET.iter().position(|c| *c == byte).unwrap() as u32;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    out
}
