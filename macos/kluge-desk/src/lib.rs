//! The Kluge load window. A view: it shows what `kluge load --json` and
//! `kluge logs` print, and it has no control that changes a run.
//! See docs/spec/desktop.md "The load window".

pub mod draw;
pub mod model;

use skia_safe::{surfaces, AlphaType, ColorType, EncodedImageFormat, ImageInfo};

/// How bright the light around a busy cell is, 0 to 1. The window does
/// not animate: it redraws when a read, a click, or a resize changes it,
/// and sleeps otherwise.
const LIGHT: f32 = 0.6;

/// One frame, onto a canvas whose pixels are `scale` to a point.
pub fn frame(canvas: &skia_safe::Canvas, view: &model::View, width: f32, height: f32, scale: f32) {
    canvas.save();
    canvas.scale((scale, scale));
    draw::draw(canvas, view, width, height, 0.0);
    draw::light(canvas, view, width, height, LIGHT);
    canvas.restore();
}

/// Draw one frame of `view` and encode it as a PNG. `scale` is pixels
/// for each point.
pub fn png(view: &model::View, scale: f32) -> Option<Vec<u8>> {
    let size = ((draw::WIDTH * scale) as i32, (draw::HEIGHT * scale) as i32);
    let mut surface = surfaces::raster_n32_premul(size)?;
    frame(surface.canvas(), view, draw::WIDTH, draw::HEIGHT, scale);
    let image = surface.image_snapshot();
    let data = image.encode(None, EncodedImageFormat::PNG, None)?;
    Some(data.as_bytes().to_vec())
}

/// Draw one frame into a window's pixels, each 0x00RRGGBB.
pub fn paint(pixels: &mut [u32], view: &model::View, width: u32, height: u32, scale: f32) -> bool {
    // 0x00RRGGBB on a little-endian machine is B, G, R, then the spare byte.
    let info = ImageInfo::new((width as i32, height as i32), ColorType::BGRA8888, AlphaType::Premul, None);
    let row = width as usize * 4;
    let bytes = unsafe { std::slice::from_raw_parts_mut(pixels.as_mut_ptr() as *mut u8, pixels.len() * 4) };
    let Some(mut onto) = surfaces::wrap_pixels(&info, bytes, row, None) else {
        return false;
    };
    frame(onto.canvas(), view, width as f32 / scale, height as f32 / scale, scale);
    true
}
