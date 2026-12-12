use kluge_cli::submit_body;

fn args(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_string()).collect()
}

fn write_job(name: &str, text: &str) -> String {
    let dir = std::env::temp_dir().join(format!("kluge-export-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("job.sbatch");
    std::fs::write(&path, text).unwrap();
    path.to_string_lossy().to_string()
}

#[test]
fn submit_copies_set_names_and_skips_unset() {
    let path = write_job("pair", "#SBATCH --export=FOO,BAR\ntrue\n");
    let body = submit_body(&args(&["kluge", "run", &path]), &[("FOO", "yes")]).unwrap();
    let spec: serde_json::Value = serde_json::from_str(&body).unwrap();
    let with = spec["with"].as_array().expect("with");
    assert!(
        with.iter().any(|pair| pair[0] == "FOO" && pair[1] == "yes"),
        "{body}"
    );
    assert!(with.iter().all(|pair| pair[0] != "BAR"), "{body}");
}

#[test]
fn submit_export_none_adds_nothing() {
    let path = write_job("none", "#SBATCH --export=NONE\ntrue\n");
    let body = submit_body(&args(&["kluge", "run", &path]), &[("FOO", "yes")]).unwrap();
    let spec: serde_json::Value = serde_json::from_str(&body).unwrap();
    let with = spec["with"].as_array().cloned().unwrap_or_default();
    assert!(with.is_empty(), "{body}");
}

#[test]
fn submit_export_all_is_refused() {
    let path = write_job("all", "#SBATCH --export=ALL\ntrue\n");
    let err = submit_body(&args(&["kluge", "run", &path]), &[("FOO", "yes")]).unwrap_err();
    assert!(err.contains("ALL") || err.contains("export"), "{err}");
}
