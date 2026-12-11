use kluge_cli::{complete, completion_script};

fn s(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|p| (*p).to_string()).collect()
}

#[test]
fn verbs_after_kluge() {
    let got = complete(&s(&["kluge"]), &[], &[], &[], &[]);
    for verb in ["run", "status", "logs", "cancel", "watch", "explain", "debug", "attach"] {
        assert!(got.iter().any(|item| item == verb), "{got:?}");
    }
}

#[test]
fn files_after_run() {
    let files = s(&["train.py", "notes.txt", "job.sbatch", "run.kluge", "go.sh"]);
    let got = complete(&s(&["kluge", "run"]), &files, &[], &[], &[]);
    assert_eq!(
        got,
        s(&["train.py", "job.sbatch", "run.kluge", "go.sh"])
    );
}

#[test]
fn gpus_after_on() {
    let got = complete(&s(&["kluge", "run", "train.py", "on"]), &[], &s(&["h100", "mi300"]), &[], &[]);
    assert_eq!(got, s(&["h100", "mi300"]));
}

#[test]
fn durations_after_for() {
    let got = complete(&s(&["kluge", "run", "train.py", "for"]), &[], &[], &[], &[]);
    assert_eq!(got, s(&["30m", "6h", "6 hours"]));
}

#[test]
fn runs_after_logs_or_cancel() {
    let runs = s(&["ablation", "other"]);
    assert_eq!(complete(&s(&["kluge", "logs"]), &[], &[], &runs, &[]), runs);
    assert_eq!(complete(&s(&["kluge", "cancel"]), &[], &[], &runs, &[]), runs);
}

#[test]
fn run_names_follow_name_attach_and_explain() {
    let runs = s(&["ablation", "other"]);
    assert_eq!(
        complete(&s(&["kluge", "run", "train.py", "name"]), &[], &[], &runs, &[]),
        runs
    );
    assert_eq!(complete(&s(&["kluge", "attach"]), &[], &[], &runs, &[]), runs);
    assert_eq!(complete(&s(&["kluge", "explain"]), &[], &[], &runs, &[]), runs);
}

#[test]
fn on_offers_counts_then_types_and_a_typed_count_keeps_the_types() {
    let counts = s(&["1", "8"]);
    let gpus = s(&["h100", "h200"]);
    let got = complete(
        &s(&["kluge", "run", "train.py", "on"]),
        &[],
        &gpus,
        &[],
        &counts,
    );
    assert_eq!(got, s(&["1", "8", "h100", "h200"]));
    let got = complete(
        &s(&["kluge", "run", "train.py", "on", "8"]),
        &[],
        &gpus,
        &[],
        &counts,
    );
    assert_eq!(got, gpus);
}

#[test]
fn across_offers_the_machine_counts() {
    let counts = s(&["1", "4"]);
    let got = complete(
        &s(&["kluge", "run", "train.py", "across"]),
        &[],
        &[],
        &[],
        &counts,
    );
    assert_eq!(got, counts);
}

#[test]
fn scripts_pass_the_words_already_typed() {
    let bash = completion_script("bash");
    assert!(bash.contains("kluge complete"), "{bash}");
    assert!(bash.contains("COMP_WORDS"), "{bash}");
    let zsh = completion_script("zsh");
    assert!(zsh.contains("kluge complete") && zsh.contains("words"), "{zsh}");
    let fish = completion_script("fish");
    assert!(
        fish.contains("kluge complete") && fish.contains("commandline"),
        "{fish}"
    );
}

#[test]
fn the_binary_completes_the_words_it_is_given() {
    let (code, out) = kluge_cli::main_with(&s(&["kluge", "complete", "kluge", "for"]), None);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("30m") && out.contains("6h"), "{out}");
}

#[test]
fn scripts_name_the_shell() {
    for shell in ["bash", "zsh", "fish"] {
        let script = completion_script(shell);
        assert!(script.contains("kluge"), "{script}");
        assert!(script.contains(shell), "{script}");
        assert!(script.contains("complete"), "{script}");
    }
}
