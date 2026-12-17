//! E28-T3: the team volume's files assume nothing about Docker Desktop.
use std::path::Path;

fn read(path: &str) -> String {
    let full = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(path);
    std::fs::read_to_string(&full).unwrap_or_else(|err| panic!("{path}: {err}"))
}

#[test]
fn the_old_file_is_gone() {
    let old = Path::new(env!("CARGO_MANIFEST_DIR")).join("../deploy/local/team-volume.yaml");
    assert!(!old.exists(), "deploy/local/team-volume.yaml is still there");
}

#[test]
fn the_server_takes_the_clusters_address_class_and_a_node_with_no_gpu() {
    let server = read("deploy/team-volume/server.yaml");
    assert!(!server.contains("clusterIP"), "a fixed address:\n{server}");
    assert!(!server.contains("storageClassName"), "a named storage class:\n{server}");
    assert!(!server.contains("nodeSelector:"), "a node selector:\n{server}");
    assert!(
        server.contains("- key: kluge.dev/gpu\n                    operator: DoesNotExist"),
        "the server is not kept off the GPU nodes:\n{server}"
    );
    assert!(server.contains("sed -i s/insecure/secure/"), "the export is not secure:\n{server}");
}

#[test]
fn the_claim_points_at_the_address_lib_sh_reads() {
    let claim = read("deploy/team-volume/claim.yaml");
    assert!(claim.contains("server: ${SERVER}"), "{claim}");
    assert!(!claim.contains("10.96."), "{claim}");
    let lib = read("deploy/team-volume/lib.sh");
    assert!(lib.contains("team_volume_up()"), "{lib}");
    assert!(lib.contains("team_volume_down()"), "{lib}");
    assert!(lib.contains("jsonpath={.spec.clusterIP}"), "{lib}");
}

#[test]
fn the_local_scripts_use_it() {
    assert!(read("deploy/local/install.sh").contains("team_volume_up"));
    assert!(read("deploy/local/down.sh").contains("team_volume_down"));
}
