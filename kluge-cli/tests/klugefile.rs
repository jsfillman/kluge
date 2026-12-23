//! E25-T6: the binary reads the Klugefile, and an sbatch file takes the layers.
use std::process::Command;

const KLUGEFILE: &str = "use busybox\non sim\nfor 1h\ndir /scratch/kluge\n";

fn project(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("kluge-layers-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("Klugefile"), KLUGEFILE).unwrap();
    dir
}

fn spec(dir: &std::path::Path, args: &[&str]) -> serde_json::Value {
    let out = Command::new(env!("CARGO_BIN_EXE_kluge"))
        .args(args)
        .arg("--json")
        .current_dir(dir)
        .env_remove("KLUGE_API")
        .env("HOME", dir.join("no-home"))
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let value: serde_json::Value = serde_json::from_str(text.trim()).unwrap_or_else(|_| panic!("{text}"));
    assert_eq!(out.status.code(), Some(0), "{text}");
    value["spec"].clone()
}

#[test]
fn a_typed_command_takes_the_klugefile() {
    let dir = project("typed");
    let spec = spec(&dir, &["run", "train.py"]);
    assert_eq!(spec["image"], "busybox", "{spec}");
    assert_eq!(spec["on"]["kind"], "sim", "{spec}");
    assert_eq!(spec["duration"], 3600, "{spec}");
    assert_eq!(spec["dir"], "/scratch/kluge", "{spec}");
}

#[test]
fn a_subdirectory_finds_the_klugefile_above_it() {
    let dir = project("sub");
    let spec = spec(&dir.join("sub"), &["run", "train.py"]);
    assert_eq!(spec["image"], "busybox", "{spec}");
}

#[test]
fn a_typed_phrase_overrides_the_klugefile() {
    let dir = project("over");
    let spec = spec(&dir, &["run", "train.py", "for", "2h"]);
    assert_eq!(spec["duration"], 7200, "{spec}");
    assert_eq!(spec["image"], "busybox", "{spec}");
}

#[test]
fn a_kluge_file_sits_between_the_klugefile_and_the_command() {
    let dir = project("file");
    std::fs::write(dir.join("a.kluge"), "run train.py\nuse alpine:3\nname a\n").unwrap();
    let spec = spec(&dir, &["run", "a.kluge", "name", "b"]);
    assert_eq!(spec["image"], "alpine:3", "{spec}");
    assert_eq!(spec["name"], "b", "{spec}");
    assert_eq!(spec["duration"], 3600, "{spec}");
}

#[test]
fn an_sbatch_file_takes_its_image_and_type_from_the_klugefile() {
    let dir = project("sbatch");
    std::fs::write(
        dir.join("job.sbatch"),
        "#!/bin/bash\n#SBATCH --job-name=two\n#SBATCH --nodes=2\n#SBATCH --gres=gpu:4\nsrun hostname\n",
    )
    .unwrap();
    let spec = spec(&dir, &["run", "job.sbatch"]);
    assert_eq!(spec["image"], "busybox", "{spec}");
    assert_eq!(spec["on"], serde_json::json!({"count": 4, "kind": "sim"}), "{spec}");
    assert_eq!(spec["across"], 2, "{spec}");
    assert_eq!(spec["duration"], 3600, "{spec}");
    assert_eq!(spec["script"], "srun hostname", "{spec}");
}

#[test]
fn a_typed_phrase_overrides_an_sbatch_file() {
    let dir = project("sbatch-over");
    std::fs::write(
        dir.join("job.sbatch"),
        "#!/bin/bash\n#SBATCH --job-name=two\n#SBATCH --time=00:10:00\nsrun hostname\n",
    )
    .unwrap();
    let spec = spec(&dir, &["run", "job.sbatch", "use", "bash:5", "name", "three"]);
    assert_eq!(spec["image"], "bash:5", "{spec}");
    assert_eq!(spec["name"], "three", "{spec}");
    assert_eq!(spec["duration"], 600, "{spec}");
}
