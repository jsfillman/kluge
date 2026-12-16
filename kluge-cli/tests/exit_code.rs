//! E25-T8: `kluge run` that follows a run ends as the run did.
use std::io::{Read, Write};
use std::net::TcpListener;

/// A controller whose one run is, after its first read, in `row`'s state.
/// With no row it stops answering.
fn run(row: Option<&'static str>, flags: &[&str]) -> (i32, String) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let mut reads = 0;
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut buf = [0u8; 8192];
            let n = stream.read(&mut buf).unwrap_or(0);
            let text = String::from_utf8_lossy(&buf[..n]).to_string();
            let body = if text.starts_with("POST /check ") {
                "[]".to_string()
            } else if text.starts_with("POST /runs ") {
                r#"{"name":"demo","number":7}"#.to_string()
            } else if text.starts_with("GET /runs ") {
                reads += 1;
                match row {
                    _ if reads == 1 => r#"[{"number":7,"name":"demo","state":"running"}]"#.to_string(),
                    Some(row) => format!("[{row}]"),
                    None => return,
                }
            } else {
                "a line\n".to_string()
            };
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    let mut args: Vec<String> = ["kluge", "run", "train.py", "on", "1", "h100", "for", "1h", "name", "demo"].map(str::to_string).to_vec();
    args.extend(flags.iter().map(|flag| flag.to_string()));
    let mut out = Vec::new();
    let code = kluge_cli::main_stream(
        &args,
        Some(&base),
        &mut kluge_cli::Stream { out: &mut out, stop: &|| false, pause: std::time::Duration::ZERO },
    );
    (code, String::from_utf8(out).unwrap())
}

#[test]
fn the_code_is_the_runs() {
    for (row, want) in [
        (r#"{"number":7,"name":"demo","state":"succeeded","exit":null}"#, 0),
        (r#"{"number":7,"name":"demo","state":"failed","exit":3}"#, 3),
        (r#"{"number":7,"name":"demo","state":"failed","exit":null}"#, 1),
        // An API from before the code was in the row.
        (r#"{"number":7,"name":"demo","state":"failed"}"#, 1),
        (r#"{"number":7,"name":"demo","state":"cancelled","exit":null}"#, 1),
        (r#"{"number":8,"name":"other","state":"succeeded","exit":null}"#, 1),
    ] {
        let (code, out) = run(Some(row), &[]);
        assert_eq!(code, want, "{row}\n{out}");
        assert!(!out.contains("may still be going"), "{out}");
    }
}

#[test]
fn an_api_that_stops_answering_is_not_a_failed_run() {
    let (code, out) = run(None, &[]);
    assert_eq!(code, 1, "{out}");
    assert!(out.ends_with("run 7 may still be going: the API stopped answering\n"), "{out}");
}

#[test]
fn json_answers_for_the_submit() {
    assert_eq!(run(Some(r#"{"number":7,"name":"demo","state":"failed","exit":3}"#), &["--json"]).0, 0);
}
