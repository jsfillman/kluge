use kluge_check::{lex, render_workload, resolve};

fn yaml(text: &str) -> String {
    render_workload(&resolve(&[], &lex(text).unwrap(), &[]).unwrap())
}

#[test]
fn multi_node_script_uses_launch() {
    let yaml = yaml("name train\nacross 4\nfor 1h\nrun \"\"\"\necho hi\n\"\"\"\n");
    assert!(yaml.contains("- /kluge/launch\n"), "{yaml}");
    assert!(yaml.contains("mountPath: /kluge/launch"), "{yaml}");
    assert!(yaml.contains("mountPath: /kluge/wait"), "{yaml}");
    assert!(yaml.contains("mountPath: /kluge/srun"), "{yaml}");
    assert!(yaml.contains("export PATH=\"/kluge:${PATH}\""), "{yaml}");
    assert!(yaml.contains("exec /kluge/wait"), "{yaml}");
    assert!(yaml.contains("eval \"exec ${line}\""), "{yaml}");
}

#[test]
fn the_launch_files_can_be_executed() {
    let yaml = yaml("name train\nacross 4\nfor 1h\nrun \"\"\"\necho hi\n\"\"\"\n");
    assert!(
        yaml.contains("configMap:\n                name: train-kluge\n                defaultMode: 365\n"),
        "{yaml}"
    );
    let one = yaml_of_one();
    assert!(
        one.contains("configMap:\n          name: train-kluge\n          defaultMode: 365\n"),
        "{one}"
    );
}

fn yaml_of_one() -> String {
    yaml("name train\nfor 1h\nrun \"\"\"\necho hi\n\"\"\"\n")
}

#[test]
fn srun_keeps_each_argument_and_runs_it_on_node_zero() {
    let yaml = yaml("name train\nacross 4\nfor 1h\nrun \"\"\"\necho hi\n\"\"\"\n");
    assert!(yaml.contains("printf '%q ' \"$@\" > \"${dir}/srun.tmp\""), "{yaml}");
    assert!(yaml.contains("mv \"${dir}/srun.tmp\" \"${dir}/srun\""), "{yaml}");
    assert!(yaml.contains("\n    \"$@\"\n"), "{yaml}");
}

#[test]
fn single_script_stays_on_the_script() {
    let yaml = yaml("name train\nfor 1h\nrun \"\"\"\necho hi\n\"\"\"\n");
    assert!(yaml.contains("- /kluge/script\n"), "{yaml}");
    assert!(!yaml.contains("- /kluge/launch\n"), "{yaml}");
    assert!(!yaml.contains("mountPath: /kluge/launch"), "{yaml}");
}

#[test]
fn argv_across_machines_stays_argv() {
    let yaml = yaml("run train.py --epochs 10\non 8 h100\nacross 4\nfor 1h\nname train\n");
    assert!(yaml.contains("- \"train.py\"\n"), "{yaml}");
    assert!(!yaml.contains("/kluge/launch"), "{yaml}");
    assert!(!yaml.contains("/kluge/srun"), "{yaml}");
}

/// `bash:5` keeps bash in /usr/local/bin. The container command already
/// finds it on PATH, and so must the files it runs by name.
#[test]
fn the_launch_files_find_bash_on_the_path() {
    let yaml = yaml("name train\nacross 4\nfor 1h\nrun \"\"\"\necho hi\n\"\"\"\n");
    assert_eq!(yaml.matches("#!/usr/bin/env bash\n").count(), 3, "{yaml}");
    assert!(!yaml.contains("#!/bin/bash"), "{yaml}");
}
