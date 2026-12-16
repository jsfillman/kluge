//! E27-T2: rows the caller may not read, and what is mine.
use kluge_cli::main_with;
use std::io::{Read, Write};
use std::net::TcpListener;

const ROWS: &str = r#"[
{"number":4,"name":"train","state":"running","gpus":2,"age":60,"explain":"","across":1,"for":3600,"owner":"ada","mine":true},
{"number":5,"name":"","state":"running","gpus":4,"age":60,"explain":"","across":1,"for":3600,"owner":"","mine":false},
{"number":6,"name":"theirs","state":"pending","gpus":4,"age":60,"explain":"","across":1,"for":3600,"owner":"bo","mine":false}]"#;

fn kluge(words: &str) -> (i32, String) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut buf = [0u8; 8192];
            let n = stream.read(&mut buf).unwrap_or(0);
            let request = String::from_utf8_lossy(&buf[..n]).to_string();
            let body = if request.starts_with("GET /pool") { r#"[{"kind":"sim","gpus":4,"count":2}]"# } else { ROWS };
            let _ = stream.write_all(
                format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes(),
            );
        }
    });
    let args: Vec<String> = format!("kluge {words}").split(' ').map(str::to_string).collect();
    main_with(&args, Some(&format!("{addr}")))
}

#[test]
fn load_counts_only_the_callers_runs_as_mine() {
    let (_, out) = kluge("load --json");
    let value: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(value["cluster"]["busy"], 6, "{out}");
    assert_eq!(value["mine"]["running"], 2, "{out}");
    assert_eq!(value["mine"]["waitingGpuHours"], 0.0, "{out}");
    assert_eq!(value["waits"].as_array().unwrap().len(), 1, "{out}");
}

#[test]
fn a_run_with_no_name_is_a_dash() {
    let (_, out) = kluge("status");
    assert!(out.contains("\n5 - running 4 60\n"), "{out}");
    let (_, menu) = kluge("menu");
    assert!(menu.contains("- #5 running 4 60"), "{menu}");
}
