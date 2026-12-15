use kluge_check::{lex, resolve, AdmitView, FsView, NodeFact};
use kluge_controller::{handle_check, open, Run};
use std::io::{Read, Write};

fn context() -> Run {
    Run {
        spec: resolve(&[], &lex("run t\nfor 1h\n").unwrap(), &[]).unwrap(),
        view: AdmitView {
            allow: vec!["registry.example.com/".to_string()],
            require_digest: false,
            pull_ok: true,
            live_names: Vec::new(),
            teams: vec!["kernel-search".to_string()],
            caller: Some("ada".to_string()),
            max_wall_secs: 8 * 60 * 60,
        },
        nodes: (0..8)
            .map(|_| NodeFact {
                kind: "h100".to_string(),
                gpus: 8,
                healthy: true,
                free: true,
            })
            .collect(),
        quota: 64,
        fs: FsView {
            root: "/scratch/team".to_string(),
            existing: vec!["/scratch/team".to_string()],
            links: Vec::new(),
        },
    }
}

const TAIL: &str = "use registry.example.com/train:1\\nteam kernel-search\\nname ok\\ndir /scratch/team\\n";

fn post(path: &str, body: &str) -> (u16, String) {
    let handle = open(context()).unwrap();
    let mut stream = std::net::TcpStream::connect(handle.addr).unwrap();
    let raw = format!(
        "POST {path} HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(raw.as_bytes()).unwrap();
    let mut out = String::new();
    stream.read_to_string(&mut out).unwrap();
    let status = out.split(' ').nth(1).unwrap().parse().unwrap();
    let body = out.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
    (status, body)
}

fn review(text: &str) -> serde_json::Value {
    let body = format!(
        r#"{{"request":{{"uid":"u1","object":{{"spec":{{"text":"{text}"}}}}}}}}"#
    );
    let (status, response) = post("/admit", &body);
    assert_eq!(status, 200, "{response}");
    serde_json::from_str(&response).unwrap()
}

fn check(text: &str) -> serde_json::Value {
    let (status, response) = handle_check("POST", &format!(r#"{{"text":"{text}"}}"#), &context());
    assert_eq!(status, 200, "{response}");
    serde_json::from_str(&response).unwrap()
}

#[test]
fn the_webhook_refuses_a_sentence_with_no_for() {
    let answer = review(&format!("run train.py\\non 8 h100\\n{TAIL}"));
    assert_eq!(answer["response"]["allowed"], false, "{answer}");
    let message = answer["response"]["status"]["message"].as_str().unwrap();
    assert!(message.contains("parse.duration"), "{message}");
}

#[test]
fn check_refuses_a_sentence_with_no_for() {
    let list = check(&format!("run train.py\\non 8 h100\\n{TAIL}"));
    assert_eq!(list[0]["code"], "parse.duration", "{list}");
    assert_eq!(list[0]["message"], "for is missing", "{list}");
}

#[test]
fn the_webhook_refuses_a_sentence_with_no_on() {
    let answer = review(&format!("run train.py\\nfor 1h\\n{TAIL}"));
    assert_eq!(answer["response"]["allowed"], false, "{answer}");
    let message = answer["response"]["status"]["message"].as_str().unwrap();
    assert!(message.contains("pool.shape"), "{message}");
}

#[test]
fn check_refuses_a_sentence_with_no_on() {
    let list = check(&format!("run train.py\\nfor 1h\\n{TAIL}"));
    assert_eq!(list[0]["code"], "pool.shape", "{list}");
    assert_eq!(list[0]["message"], "on is missing", "{list}");
}

#[test]
fn the_webhook_names_the_code_for_a_missing_run_and_a_bad_duration() {
    let answer = review(&format!("on 8 h100\\nfor 1h\\n{TAIL}"));
    assert_eq!(answer["response"]["allowed"], false);
    let message = answer["response"]["status"]["message"].as_str().unwrap();
    assert!(message.contains("parse.run"), "{message}");
    let answer = review(&format!("run train.py\\non 8 h100\\nfor soon\\n{TAIL}"));
    assert_eq!(answer["response"]["allowed"], false);
    let message = answer["response"]["status"]["message"].as_str().unwrap();
    assert!(message.contains("parse.duration"), "{message}");
}

#[test]
fn check_answers_a_bad_duration_with_the_cli_diagnostic() {
    let list = check(&format!("run train.py\\non 8 h100\\nfor soon\\n{TAIL}"));
    assert_eq!(list[0]["code"], "parse.duration", "{list}");
    assert_eq!(list[0]["message"], "for did not parse", "{list}");
}

#[test]
fn post_runs_refuses_a_spec_with_no_duration() {
    let spec = resolve(
        &[],
        &lex("run train.py\non 8 h100\nuse registry.example.com/train:1\nteam kernel-search\nname ok\ndir /scratch/team\n").unwrap(),
        &[],
    )
    .unwrap();
    let (status, response) = post("/runs", &serde_json::to_string(&spec).unwrap());
    assert_eq!(status, 400, "{response}");
    assert!(response.contains("parse.duration"), "{response}");
}

#[test]
fn a_remote_script_name_is_not_looked_for_on_the_controller() {
    let list = check(&format!("run train.py\\non 8 h100\\nfor 1h\\n{TAIL}"));
    assert_eq!(list.as_array().unwrap().len(), 0, "{list}");
}

#[test]
fn a_script_block_is_a_run() {
    let text = "name ok\\nuse registry.example.com/train:1\\nteam kernel-search\\non 8 h100\\nfor 1h\\ndir /scratch/team\\nrun \\\"\\\"\\\"\\nhostname\\n\\\"\\\"\\\"\\n";
    let list = check(text);
    assert_eq!(list.as_array().unwrap().len(), 0, "{list}");
    let answer = review(text);
    assert_eq!(answer["response"]["allowed"], true, "{answer}");
}
