//! E22-T3: the window's pixels are 0x00RRGGBB. The first screenshot had
//! red and blue swapped, which a `--png` cannot show.
use kluge_desk::{draw, model::View};

#[test]
fn the_window_shows_the_accent_as_cyan() {
    let mut view = View::default();
    view.read(Ok(include_str!("fixtures/load.json")));
    let (width, height) = (draw::WIDTH as u32, draw::HEIGHT as u32);
    let mut pixels = vec![0u32; (width * height) as usize];
    assert!(kluge_desk::paint(&mut pixels, &view, width, height, 1.0));
    // The bar left of the name is ST-UI's primary accent, 00CCFF.
    let bar = pixels[(37 * width + 22) as usize] & 0x00FF_FFFF;
    assert_eq!(format!("{bar:06X}"), "00CCFF");
}
