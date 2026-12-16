//! E25-T7: quotes keep a word of a one-line run together.
use kluge_check::{check_invariants, lex, render_sentence, resolve, Code};

fn words(line: &str) -> Vec<String> {
    resolve(&[], &lex(&format!("run {line}\nfor 1h\n")).unwrap(), &[]).unwrap().run
}

#[test]
fn quotes_keep_a_word_together() {
    assert_eq!(words(r#"sh -c "echo a;  echo b""#), ["sh", "-c", "echo a;  echo b"]);
    assert_eq!(words(r#"python -c 'print("x \ y")'"#), ["python", "-c", r#"print("x \ y")"#]);
    assert_eq!(words(r#"a --x="1 2" b"#), ["a", "--x=1 2", "b"]);
    assert_eq!(words(r#"a "" b"#), ["a", "", "b"]);
    assert_eq!(words(r#"a "say \"hi\" \\ \n" b\ c"#), ["a", r#"say "hi" \ \n"#, "b c"]);
    assert_eq!(words("python  train.py   --lr 3"), ["python", "train.py", "--lr", "3"]);
}

#[test]
fn nothing_is_expanded() {
    assert_eq!(words(r#"echo $HOME "$HOME" *"#), ["echo", "$HOME", "$HOME", "*"]);
}

#[test]
fn a_hash_between_quotes_is_not_a_comment() {
    assert_eq!(words(r#"sh -c 'echo $# # note' # a comment"#), ["sh", "-c", "echo $# # note"]);
}

#[test]
fn an_open_quote_is_refused() {
    for line in [r#"run sh -c "echo a"#, "run echo don't"] {
        let found = check_invariants(&format!("{line}\nfor 1h\n"));
        let item = found.iter().find(|item| item.code == Code::ParseRun).unwrap_or_else(|| panic!("{line}: {found:?}"));
        assert_eq!(item.message, "a quote is not closed");
    }
}

#[test]
fn the_sentence_reads_back_as_the_same_run() {
    for line in [
        r#"sh -c "echo a;  echo b""#,
        r#"python -c 'print("x")'"#,
        r#"a "" 'it'\''s "so"' b\\c 'x # y'"#,
        "python train.py --lr 3",
    ] {
        let spec = resolve(&[], &lex(&format!("run {line}\nfor 1h\n")).unwrap(), &[]).unwrap();
        let text = render_sentence(&spec);
        assert_eq!(resolve(&[], &lex(&text).unwrap(), &[]).unwrap().run, spec.run, "{text}");
    }
    let plain = resolve(&[], &lex("run sh -c \"a; b\"\nfor 1h\n").unwrap(), &[]).unwrap();
    assert!(render_sentence(&plain).starts_with("run sh -c \"a; b\"\n"));
}
