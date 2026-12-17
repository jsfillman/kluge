//! E26-T2: `kluge load` builds its snapshot from the live API.
use kluge_cli::main_with;
use std::io::{Read, Write};
use std::net::TcpListener;

/// A recorded controller with a pool of two machines of four `sim`.
fn serve(runs: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let line = req.lines().next().unwrap_or("");
            let (status, body) = if line.starts_with("GET /runs ") {
                (200, runs)
            } else if line.starts_with("GET /pool ") {
                (200, r#"[{"kind":"sim","gpus":4,"count":2}]"#)
            } else {
                (404, "")
            };
            let response = format!(
                "HTTP/1.1 {status} OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    format!("http://{addr}")
}

fn args(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_string()).collect()
}

const TWO: &str = r#"[
{"name":"train","state":"running","gpus":4,"age":600,"explain":"","across":1,"for":3600},
{"name":"big","state":"pending","gpus":8,"age":120,"explain":"8 more needed","across":2,"for":7200},
{"name":"old","state":"succeeded","gpus":1,"age":9000,"explain":"","across":1,"for":600}
]"#;

#[test]
fn load_counts_the_live_runs_against_the_live_pool() {
    let base = serve(TWO);
    let (code, out) = main_with(&args(&["kluge", "load"]), Some(&base));
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("cluster\nbusy 4\n"), "{out}");
    assert!(out.contains("mine\nrunning 4\n"), "{out}");
    // 8 GPUs for 2 hours is 16 GPU-hours waiting.
    assert!(out.contains("waiting 16.000"), "{out}");
    assert!(out.lines().any(|line| line.starts_with("big ")), "{out}");
    assert!(!out.contains("old"), "{out}");
}

#[test]
fn load_json_is_one_object() {
    let base = serve(TWO);
    let (code, out) = main_with(&args(&["kluge", "load", "--json"]), Some(&base));
    assert_eq!(code, 0, "{out}");
    let value: serde_json::Value = serde_json::from_str(&out).expect(&out);
    assert_eq!(value["pool"], serde_json::json!([{"kind": "sim", "gpus": 4, "count": 2}]));
    assert_eq!(value["cluster"]["busy"], 4, "{out}");
    assert_eq!(value["cluster"]["free"].as_u64().unwrap() + value["cluster"]["held"].as_u64().unwrap(), 4, "{out}");
    assert_eq!(value["mine"]["running"], 4, "{out}");
    assert_eq!(value["mine"]["waitingGpuHours"], 16.0, "{out}");
    let waits = value["waits"].as_array().unwrap();
    let big = waits.iter().find(|wait| wait["name"] == "big").expect(&out);
    assert!(big["completionHours"].as_f64().unwrap() >= big["startHours"].as_f64().unwrap() + 2.0, "{out}");
    assert_eq!(value["runs"].as_array().unwrap().len(), 3, "{out}");
    assert_eq!(value["runs"][1]["explain"], "8 more needed", "{out}");
}

#[test]
fn load_page_is_the_html_page() {
    let base = serve(TWO);
    let (code, out) = main_with(&args(&["kluge", "load", "--page"]), Some(&base));
    assert_eq!(code, 0, "{out}");
    assert!(out.starts_with("<!DOCTYPE html>"), "{out}");
    assert!(out.contains("busy 4"), "{out}");
}

#[test]
fn load_with_no_address_needs_a_cluster() {
    let (code, out) = main_with(&args(&["kluge", "load"]), None);
    assert_eq!(code, 1, "{out}");
    assert_eq!(out, "load needs a cluster");
}
