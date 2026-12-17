//! E25-T7: a typed command with quotes inside it.
use kluge_cli::parse_invocation;

fn args(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_string()).collect()
}

#[test]
fn a_typed_command_keeps_its_inner_quotes() {
    let spec = parse_invocation(&args(&["kluge", "run", r#"sh -c "echo a; echo b""#, "on", "1", "h100", "for", "1h"])).unwrap();
    assert_eq!(spec.run, ["sh", "-c", "echo a; echo b"]);
}

/// The shell took the quotes off. The suggestion puts them back.
#[test]
fn the_suggestion_quotes_what_the_shell_unquoted() {
    let err = parse_invocation(&args(&["kluge", "run", "sh", "-c", "echo a; echo b", "on", "1", "h100"])).unwrap_err();
    assert!(err.contains(r#"kluge run 'sh -c "echo a; echo b"' on 1 h100"#), "{err}");
}

/// The same, from the binary's own path, where the checks answer first.
#[test]
fn the_refusal_a_person_sees_has_the_quoted_command() {
    for words in [&["sh", "-c", "echo a; echo b"][..], &["python", "-u", "train.py"]] {
        let mut line = args(&["kluge", "run"]);
        line.extend(args(words));
        line.extend(args(&["on", "1", "h100", "for", "1h"]));
        let (code, out) = kluge_cli::main_with(&line, None);
        let want = if words[0] == "sh" { r#"kluge run 'sh -c "echo a; echo b"' on 1 h100 for 1h"# } else { "kluge run 'python -u train.py' on 1 h100 for 1h" };
        assert_eq!(code, 1, "{out}");
        assert!(out.contains("parse.unknown") && out.contains(want), "{out}");
    }
}
