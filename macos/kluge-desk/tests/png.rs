//! E26-T3: `--png` draws one frame without opening a window.
use std::process::Command;

fn fixture(name: &str) -> String {
    format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

/// Width and height from a PNG's header.
fn size(bytes: &[u8]) -> (u32, u32) {
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    let number = |at: usize| u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    (number(16), number(20))
}

#[test]
fn png_writes_a_frame_of_the_stated_size() {
    let path = std::env::temp_dir().join(format!("kluge-desk-{}.png", std::process::id()));
    let status = Command::new(env!("CARGO_BIN_EXE_kluge-desk"))
        .args(["--data", &fixture("load.json"), "--log", &fixture("train.log"), "--scale", "1", "--png"])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    let bytes = std::fs::read(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(size(&bytes), (1180, 760));
}

#[test]
fn the_frame_is_not_blank() {
    let mut view = kluge_desk::model::View::default();
    view.read(Ok(include_str!("fixtures/load.json")));
    let full = kluge_desk::png(&view, 1.0).unwrap();
    let empty = kluge_desk::png(&kluge_desk::model::View::default(), 1.0).unwrap();
    // A frame with five runs in it compresses far worse than the empty one,
    // and neither is a flat colour.
    assert!(empty.len() > 20_000, "{}", empty.len());
    assert!(full.len() > empty.len() + 20_000, "{} against {}", full.len(), empty.len());
}

#[test]
fn an_unknown_argument_is_refused() {
    let out = Command::new(env!("CARGO_BIN_EXE_kluge-desk")).arg("--cancel").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown argument --cancel"));
}
