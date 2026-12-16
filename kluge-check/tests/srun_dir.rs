//! E27-T5: `/kluge/srun` makes its directory on an NFS mount that refuses
//! to make a name that exists, with `Permission denied`.
use kluge_check::{lex, render_workload, resolve};
use std::path::Path;
use std::process::Command;

/// The rendered `/kluge/srun`, out of the ConfigMap.
fn srun() -> String {
    let yaml = render_workload(&resolve(&[], &lex("name train\nacross 2\nfor 1h\nrun \"\"\"\nsrun echo hi\n\"\"\"\n").unwrap(), &[]).unwrap());
    let start = yaml.find("\n  srun: |\n").expect("a srun file") + "\n  srun: |\n".len();
    yaml[start..]
        .lines()
        .take_while(|line| line.starts_with("    ") || line.is_empty())
        .map(|line| format!("{}\n", line.strip_prefix("    ").unwrap_or(line)))
        .collect()
}

/// A `mkdir` that does what the NFS server does under `mount`: asked to
/// make a name that exists there, it answers `Permission denied`.
const NFS_MKDIR: &str = r#"#!/bin/bash
parents=0
for arg; do [ "$arg" = -p ] && parents=1; done
for arg; do
  [ "$arg" = -p ] && continue
  parts=("$arg")
  if [ "$parents" = 1 ]; then
    parts=(); part=""
    IFS=/ read -ra names <<< "${arg#/}"
    for name in "${names[@]}"; do part="$part/$name"; parts+=("$part"); done
  fi
  for part in "${parts[@]}"; do
    if [ -e "$part" ]; then
      case "$part" in
        "$MOUNT"/*) echo "mkdir: can't create directory '$part/': Permission denied" >&2; exit 1 ;;
      esac
      [ "$parents" = 1 ] && continue
      echo "mkdir: can't create directory '$part': File exists" >&2; exit 1
    fi
    /bin/mkdir "$part" || exit 1
  done
done
"#;

fn write(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    Command::new("chmod").arg("755").arg(path).status().unwrap();
}

#[test]
fn srun_writes_its_line_when_the_home_exists_on_the_mount() {
    let scratch = std::env::temp_dir().join(format!("kluge-srun-dir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    let mount = scratch.join("scratch");
    let home = mount.join("home/owner");
    std::fs::create_dir_all(&home).unwrap();
    let bin = scratch.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    write(&bin.join("mkdir"), NFS_MKDIR);
    write(&scratch.join("srun"), &srun());
    let run_dir = home.join(".kluge/3");

    let out = Command::new("bash")
        .arg(scratch.join("srun"))
        .args(["echo", "two words", "x"])
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env("MOUNT", &mount)
        .env("KLUGE_RUN_DIR", &run_dir)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let line = std::fs::read_to_string(run_dir.join("srun"));
    let _ = std::fs::remove_dir_all(&scratch);

    assert_eq!(stderr, "", "srun said something on stderr");
    assert!(out.status.success(), "{stderr}");
    assert_eq!(stdout, "two words x\n");
    assert_eq!(line.expect("srun wrote no line for the waiting pods"), "echo two\\ words x ");
}
