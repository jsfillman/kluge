//! E24-T16: the CLI over numbered runs.
use kluge_cli::main_with;
use std::io::{Read, Write};
use std::net::TcpListener;

const ROWS: &str = r#"[
{"number":41,"name":"train","state":"running","gpus":8,"age":60,"explain":"","across":2,"for":3600},
{"number":42,"name":"train","state":"succeeded","gpus":4,"age":5,"explain":"","across":1,"for":3600},
{"number":0,"name":"older","state":"succeeded","gpus":1,"age":5,"explain":"","across":1,"for":0},
{"number":43,"name":"big","state":"pending","gpus":8,"age":5,"explain":"0 of 2 machines are free","across":2,"for":3600}]"#;

fn serve() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut buf = [0u8; 8192];
            let n = stream.read(&mut buf).unwrap_or(0);
            let request = String::from_utf8_lossy(&buf[..n]).to_string();
            let line = request.lines().next().unwrap_or("");
            let body = match line.rsplit_once(' ').map_or("", |(start, _)| start) {
                "POST /check" => "[]",
                "POST /runs" => r#"{"name":"train","number":42,"also":[41]}"#,
                "GET /runs" => ROWS,
                "GET /pool" => r#"[{"kind":"sim","gpus":4,"count":2}]"#,
                "GET /runs/42/logs" => "the log of 42\n",
                "GET /runs/train/logs" => "the log of the name\n",
                _ => "",
            };
            let _ = stream.write_all(
                format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes(),
            );
        }
    });
    format!("http://{addr}")
}

fn kluge(words: &str) -> (i32, String) {
    let args: Vec<String> = format!("kluge {words}").split(' ').map(str::to_string).collect();
    main_with(&args, Some(&serve()))
}

#[test]
fn a_submit_prints_the_number_and_follows_that_run() {
    let (code, out) = kluge("run train.py on 4 sim for 1h name train");
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("train #42\ntrain #41 has not finished\n"), "{out}");
    assert!(out.ends_with("the log of 42\n"), "{out}");
}

#[test]
fn json_carries_the_name_and_the_number() {
    let (_, out) = kluge("run train.py on 4 sim for 1h name train --json");
    let value: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!((value["name"].as_str(), value["number"].as_u64()), (Some("train"), Some(42)));
}

#[test]
fn status_shows_numbers_and_finds_by_either() {
    let (_, all) = kluge("status");
    assert_eq!(all.lines().next(), Some("RUN NAME STATE GPUS AGE"), "{all}");
    assert!(all.contains("41 train running 8 60"), "{all}");
    assert!(all.contains("\n- older succeeded"), "{all}");
    let (code, one) = kluge("status 42");
    assert_eq!((code, one.lines().count()), (0, 2), "{one}");
    assert!(one.contains("42 train succeeded"), "{one}");
    let (code, both) = kluge("status train");
    assert_eq!((code, both.lines().count()), (0, 3), "{both}");
    let (code, big) = kluge("status b");
    assert_eq!(code, 0);
    assert!(big.ends_with("0 of 2 machines are free"), "{big}");
}

#[test]
fn load_and_menu_tell_the_two_apart() {
    let (_, out) = kluge("load --json");
    let value: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(value["waits"][0]["name"], "train", "{out}");
    assert_eq!(value["waits"][0]["number"], 41, "{out}");
    let (_, menu) = kluge("menu");
    assert!(menu.contains("train #41 running 8 60"), "{menu}");
}
