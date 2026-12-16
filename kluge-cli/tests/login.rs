//! E27-T1: the token on every request, and `kluge login`.
use kluge_cli::{login, main_with, signed_in};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

const TOKEN: &str = "kluge_0123abcd";

/// An API that knows one token. It records the heads of the requests.
fn serve() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let record = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut buf = [0u8; 8192];
            let n = stream.read(&mut buf).unwrap_or(0);
            let head = String::from_utf8_lossy(&buf[..n]).to_string();
            let known = head.contains(&format!("\r\nAuthorization: Bearer {TOKEN}\r\n"));
            let path = head.split(' ').nth(1).unwrap_or("").to_string();
            record.lock().unwrap().push(head);
            let (status, body) = match (known, path.as_str()) {
                (false, _) => ("401 Unauthorized", "auth.identity: run kluge login"),
                (_, "/whoami") => ("200 OK", r#"{"user":"ada"}"#),
                _ => ("200 OK", "[]"),
            };
            let _ = stream.write_all(
                format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes(),
            );
        }
    });
    (addr.to_string(), seen)
}

fn home(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("kluge-login-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn kluge(words: &str, api: &str) -> (i32, String) {
    let args: Vec<String> = format!("kluge {words}").split(' ').map(str::to_string).collect();
    main_with(&args, Some(api))
}

#[test]
fn login_keeps_a_token_the_api_knows() {
    use std::os::unix::fs::PermissionsExt;
    let (api, _) = serve();
    let home = home("keeps");
    let (code, out) = login(Some(&api), &home, &format!("{TOKEN}\n"));
    assert_eq!((code, out.as_str()), (0, "signed in as ada"));
    let file = home.join(".kluge/token");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("{TOKEN}\n"));
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    // A file that was open to others is closed by the next login.
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(login(Some(&api), &home, TOKEN).0, 0);
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    let signed = signed_in(&api, None, Some(&home));
    assert_eq!(kluge("status", &signed).0, 0);
}

#[test]
fn login_writes_nothing_when_it_is_refused() {
    let (api, _) = serve();
    let home = home("refused");
    for input in ["kluge_wrong", "", "two words", "kluge_a\r\nX-Evil: 1"] {
        let (code, out) = login(Some(&api), &home, input);
        assert_eq!(code, 1, "{input:?}: {out}");
        assert!(input.is_empty() || !out.contains(input), "the token is not printed: {out}");
    }
    assert_eq!(login(None, &home, TOKEN).0, 1);
    assert!(!home.join(".kluge/token").exists());
}

#[test]
fn every_command_sends_the_token() {
    let (api, seen) = serve();
    let signed = signed_in(&api, Some(TOKEN.to_string()), None);
    let dir = home("files");
    for words in [
        "status".to_string(),
        "logs a".to_string(),
        "cancel a".to_string(),
        "menu".to_string(),
        "load".to_string(),
        "outputs a".to_string(),
        "run t.py on 1 sim for 1h --dry-run".to_string(),
        format!("files {}", dir.display()),
        format!("fetch a {}/x", dir.display()),
    ] {
        kluge(&words, &signed);
    }
    let seen = seen.lock().unwrap();
    assert!(seen.len() >= 10, "{}", seen.len());
    for head in seen.iter() {
        assert!(head.contains(&format!("\r\nAuthorization: Bearer {TOKEN}\r\n")), "{head}");
        assert!(head.contains(&format!("\r\nHost: {api}\r\n")), "{head}");
    }
}

#[test]
fn no_token_sends_no_header_and_says_what_to_do() {
    let (api, seen) = serve();
    let signed = signed_in(&api, None, Some(&home("none")));
    assert_eq!(signed, api);
    let (code, out) = kluge("status", &signed);
    assert_eq!(code, 1);
    assert!(out.contains("kluge login"), "{out}");
    assert!(!seen.lock().unwrap()[0].contains("Authorization"));
}
