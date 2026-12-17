use kluge_check::{inspect_root, Code};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

fn scratch(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("kluge-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

#[test]
fn a_writable_directory_inside_the_root_is_accepted() {
    let root = scratch("root-ok");
    let dir = root.join("work");
    fs::create_dir(&dir).unwrap();
    let into = root.join("results");
    fs::create_dir(&into).unwrap();
    let diagnostics = inspect_root(&root, &dir, Some(&into));
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_missing_directory_is_path_missing() {
    let root = scratch("root-missing");
    let diagnostics = inspect_root(&root, &root.join("nope"), None);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert_eq!(diagnostics[0].code, Code::PathMissing);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_directory_that_is_not_writable_says_so() {
    let root = scratch("root-locked");
    let dir = root.join("locked");
    fs::create_dir(&dir).unwrap();
    let mut permissions = fs::metadata(&dir).unwrap().permissions();
    permissions.set_mode(0o555);
    fs::set_permissions(&dir, permissions).unwrap();
    let diagnostics = inspect_root(&root, &dir, None);
    assert_eq!(diagnostics[0].code, Code::PathMissing, "{diagnostics:?}");
    assert!(
        diagnostics[0].message.contains("not writable"),
        "{diagnostics:?}"
    );
    let mut permissions = fs::metadata(&dir).unwrap().permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&dir, permissions).unwrap();
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_path_outside_the_root_is_path_escape() {
    let root = scratch("root-in");
    let outside = scratch("root-out");
    let diagnostics = inspect_root(&root, &outside, None);
    assert_eq!(diagnostics[0].code, Code::PathEscape, "{diagnostics:?}");
    let dotted = root.join("..").join(outside.file_name().unwrap());
    let diagnostics = inspect_root(&root, &dotted, None);
    assert_eq!(diagnostics[0].code, Code::PathEscape, "{diagnostics:?}");
    let _ = fs::remove_dir_all(root);
    let _ = fs::remove_dir_all(outside);
}
