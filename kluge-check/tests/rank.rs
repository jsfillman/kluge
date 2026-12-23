use kluge_check::{read_sbatch, render_workload};

fn env_after(yaml: &str, key: &str) -> String {
    let marker = format!("- name: {key}\n");
    let start = yaml.find(&marker).unwrap_or(yaml.len());
    yaml[start..].lines().take(5).collect::<Vec<_>>().join("\n")
}

#[test]
fn one_pod_index_is_zero() {
    let spec = read_sbatch(
        "#SBATCH --job-name=sample\n#SBATCH --output=out/%x-%j-%n.txt\n#SBATCH --time=01:00:00\necho hi\n",
    )
    .unwrap();
    let yaml = render_workload(&spec);
    let rank = env_after(&yaml, "RANK");
    assert!(rank.contains("value: \"0\""), "{rank}");
    assert!(!rank.contains("valueFrom"), "{rank}");
    assert!(yaml.contains("out/sample-sample-0.txt"), "{yaml}");
    assert!(!yaml.contains("job-index"), "{yaml}");
}

#[test]
fn many_pods_read_the_jobset_index() {
    let spec = read_sbatch(
        "#SBATCH --job-name=sample\n#SBATCH --nodes=4\n#SBATCH --gpus-per-node=h100:8\n#SBATCH --output=out/%n.txt\n#SBATCH --time=01:00:00\necho hi\n",
    )
    .unwrap();
    let yaml = render_workload(&spec);
    for key in ["RANK", "LOCAL_RANK", "SLURM_NODEID", "SLURM_PROCID"] {
        let block = env_after(&yaml, key);
        assert!(
            block.contains("fieldPath: metadata.labels['jobset.sigs.k8s.io/job-index']"),
            "{key}: {block}"
        );
    }
    assert!(yaml.contains("out/$(RANK).txt"), "{yaml}");
    assert!(env_after(&yaml, "MASTER_ADDR").contains("value: \"sample-workers-0-0.sample\""), "{yaml}");
    assert!(env_after(&yaml, "MASTER_PORT").contains("value: \"29500\""), "{yaml}");
    assert!(env_after(&yaml, "WORLD_SIZE").contains("value: \"4\""), "{yaml}");
    assert!(env_after(&yaml, "SLURM_NNODES").contains("value: \"4\""), "{yaml}");
}

fn hosts_of(yaml: &str) -> Vec<String> {
    let start = yaml.find("  hosts: |\n").expect("hosts key") + "  hosts: |\n".len();
    yaml[start..]
        .lines()
        .take_while(|line| line.starts_with("    "))
        .map(|line| line.trim().to_string())
        .collect()
}

#[test]
fn one_machine_is_localhost() {
    let spec = read_sbatch("#SBATCH --job-name=sample\n#SBATCH --time=01:00:00\necho hi\n").unwrap();
    let yaml = render_workload(&spec);
    assert_eq!(hosts_of(&yaml), ["localhost"], "{yaml}");
    assert!(env_after(&yaml, "MASTER_ADDR").contains("value: \"localhost\""), "{yaml}");
}

#[test]
fn many_machines_are_the_jobset_pod_names() {
    let spec = read_sbatch(
        "#SBATCH --job-name=sample\n#SBATCH --nodes=2\n#SBATCH --gpus-per-node=h100:8\n#SBATCH --time=01:00:00\necho hi\n",
    )
    .unwrap();
    let yaml = render_workload(&spec);
    assert_eq!(
        hosts_of(&yaml),
        ["sample-workers-0-0.sample", "sample-workers-1-0.sample"],
        "{yaml}"
    );
    assert!(
        env_after(&yaml, "MASTER_ADDR").contains("value: \"sample-workers-0-0.sample\""),
        "{yaml}"
    );
}
