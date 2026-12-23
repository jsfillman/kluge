//! E28-T5: the controller's image goes to GitHub Packages, tagged with its
//! commit.
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn git(args: &[&str]) -> String {
    let out = Command::new("git").args(args).current_dir(root()).output().unwrap();
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

#[test]
fn print_names_the_package_and_the_commit() {
    let out = Command::new("bash")
        .arg(root().join("deploy/image/push.sh"))
        .arg("--print")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    let commit = git(&["rev-parse", "--short=12", "HEAD"]);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        format!("ghcr.io/jsfillman/kluge-controller:{commit}\n")
    );
}

#[test]
fn a_tree_with_changes_is_not_pushed() {
    // A file that git sees, made for this test and removed after it.
    let stray = root().join("kluge-controller/.untracked-by-test");
    std::fs::create_dir_all(stray.parent().unwrap()).unwrap();
    std::fs::write(&stray, "x").unwrap();
    let out = Command::new("bash")
        .arg(root().join("deploy/image/push.sh"))
        .env("DOCKER", "false")
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&stray);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(stderr.contains("uncommitted changes"), "{stderr}");
}

#[test]
fn the_image_names_its_repository() {
    let dockerfile = std::fs::read_to_string(root().join("kluge-controller/Dockerfile")).unwrap();
    assert!(
        dockerfile.contains("LABEL org.opencontainers.image.source=\"https://github.com/jsfillman/kluge\""),
        "{dockerfile}"
    );
}

#[test]
fn the_pull_secret_is_made_from_a_token_file() {
    let lib = std::fs::read_to_string(root().join("deploy/image/lib.sh")).unwrap();
    assert!(lib.contains("image_pull_secret()"), "{lib}");
    assert!(lib.contains(r#"{"auths":{"ghcr.io":{"auth":"%s"}}}"#), "{lib}");
    assert!(lib.contains("ghcr-pull"), "{lib}");
}
