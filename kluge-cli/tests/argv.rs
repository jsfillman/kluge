use kluge_cli::parse_invocation;

fn args(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_string()).collect()
}

#[test]
fn short_sentence_equals_long_sentence() {
    let short = parse_invocation(&args(&[
        "kluge", "r", "train.py", "o", "8", "h100", "a", "4", "f", "6h",
    ]))
    .unwrap();
    let long = parse_invocation(&args(&[
        "kluge", "run", "train.py", "on", "8", "h100", "across", "4", "for", "6", "hours",
    ]))
    .unwrap();
    assert_eq!(short.run, long.run);
    assert_eq!(short.on, long.on);
    assert_eq!(short.across, long.across);
    assert_eq!(short.duration, long.duration);
}

#[test]
fn kluge_file_is_loaded() {
    let path = std::env::temp_dir().join(format!("argv-{}.kluge", std::process::id()));
    std::fs::write(&path, "run train.py\non 1 h100\nfor 1h\n").unwrap();
    let spec = parse_invocation(&args(&["kluge", "run", path.to_str().unwrap()])).unwrap();
    assert_eq!(spec.run, vec!["train.py".to_string()]);
    assert_eq!(spec.on.unwrap().count, 1);
    let _ = std::fs::remove_file(path);
}

#[test]
fn sbatch_file_is_loaded() {
    let path = std::env::temp_dir().join(format!("argv-{}.sbatch", std::process::id()));
    std::fs::write(&path, "#SBATCH --job-name=sample\necho hi\n").unwrap();
    let spec = parse_invocation(&args(&["kluge", "run", path.to_str().unwrap()])).unwrap();
    assert_eq!(spec.name.as_deref(), Some("sample"));
    assert!(spec.run.is_empty());
    assert_eq!(spec.script.as_deref(), Some("echo hi"));
    let _ = std::fs::remove_file(path);
}

#[test]
fn sto_offers_status_and_cancel() {
    let err = parse_invocation(&args(&["kluge", "sto"])).unwrap_err();
    assert!(err.contains("status"), "{err}");
    assert!(err.contains("cancel"), "{err}");
}

/// E25-T4: `-u` is the program's flag, not `use`.
#[test]
fn a_dashed_abbreviation_after_the_command_is_refused() {
    for flag in ["-u", "-n", "--o"] {
        let err = parse_invocation(&args(&["kluge", "run", "python", flag, "train.py", "on", "1", "h100", "for", "1h"]))
            .unwrap_err();
        assert!(err.contains(&format!("kluge run 'python {flag} train.py' on 1 h100 for 1h")), "{err}");
    }
}

#[test]
fn an_unquoted_argument_is_refused_with_the_quoted_command() {
    let err = parse_invocation(&args(&["kluge", "run", "python", "train.py", "--lr", "3", "on", "1", "h100"])).unwrap_err();
    assert!(err.contains("train.py"), "{err}");
    assert!(err.contains("kluge run 'python train.py --lr 3' on 1 h100"), "{err}");
}

#[test]
fn the_quoted_command_keeps_its_arguments() {
    let spec = parse_invocation(&args(&["kluge", "run", "python -u train.py --name x", "on", "1", "h100"])).unwrap();
    assert_eq!(spec.run, ["python", "-u", "train.py", "--name", "x"]);
    assert_eq!((spec.name, spec.image), (None, None));
}

#[test]
fn dashes_still_work_where_they_are_not_the_programs() {
    let whole = parse_invocation(&args(&["kluge", "run", "train.py", "--on", "8", "h100", "-n", "demo"])).unwrap();
    assert_eq!(whole.on.unwrap().count, 8);
    assert_eq!(whole.name.as_deref(), Some("demo"));
    let path = std::env::temp_dir().join(format!("argv-dash-{}.kluge", std::process::id()));
    std::fs::write(&path, "run train.py\non 1 h100\n").unwrap();
    let file = parse_invocation(&args(&["kluge", "run", path.to_str().unwrap(), "-n", "demo"])).unwrap();
    assert_eq!(file.name.as_deref(), Some("demo"));
    let _ = std::fs::remove_file(path);
}
