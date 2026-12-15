#[test]
fn status_item_displays_kluge_menu() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../macos/KlugeMenu/main.swift");
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(text.contains("NSStatusItem"), "{text}");
    assert!(text.contains("\"kluge\""), "{text}");
    assert!(text.contains("\"menu\""), "{text}");
    assert!(!text.contains("kluge cancel"), "{text}");
    assert!(!text.contains("kluge run"), "{text}");
    assert!(!text.contains("kluge sync"), "{text}");
}

/// E26-T1: an app started from Finder has no shell PATH, so the shell
/// runs the `kluge` inside its own bundle.
#[test]
fn the_shell_runs_the_kluge_in_its_bundle() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../macos/KlugeMenu/main.swift");
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(text.contains("Bundle.main"), "{text}");
    assert!(!text.contains("/usr/bin/env"), "{text}");
}
