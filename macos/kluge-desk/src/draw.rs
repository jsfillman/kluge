//! The picture. Panels, labels, and the two dials are ST-UI widgets. The
//! cells, the pills, and the log are drawn here with Skia in ST-UI's
//! colours. Coordinates are logical points with the origin at the top left.

use crate::model::{age_text, wait_text, Cell, Row, View};
use skia_safe::{
    font_style::{Slant, Weight, Width},
    gradient_shader, BlurStyle, Canvas, Color, Font, FontMgr, FontStyle, MaskFilter, Paint,
    PaintStyle, PathEffect, Point, Rect, TileMode, Typeface,
};
use st_ui::backends::skia::SkiaRenderer;
use st_ui::core::event::Rect as UiRect;
use st_ui::core::renderer::Color as UiColor;
use st_ui::core::Widget;
use st_ui::modern_widgets::{
    Alignment, KnobKind, KnobSize, LabelStyle, Panel, PanelStyle, PanelType, TextLabel,
    VectorKnob, VectorKnobProps,
};
use st_ui::tokens::{Colors, Rgba};
use std::sync::OnceLock;

pub const WIDTH: f32 = 1180.0;
pub const HEIGHT: f32 = 760.0;

const HEADER: f32 = 72.0;
const MARGIN: f32 = 20.0;
const GAP: f32 = 16.0;
const LEFT: f32 = 404.0;
const PAD: f32 = 20.0;
const TITLE: f32 = 52.0;
const ROW: f32 = 36.0;
const CELL: f32 = 44.0;
const CELL_GAP: f32 = 8.0;
const DIAL: f32 = 140.0;

const AMBER: Color = Color::from_rgb(0xFF, 0xB0, 0x20);
const GREEN: Color = Color::from_rgb(0x35, 0xD0, 0x7F);

/// A run's colour. The first three are ST-UI's accents.
pub fn run_color(index: usize) -> Color {
    const MORE: [Color; 5] = [
        Color::from_rgb(0x35, 0xD0, 0x7F),
        Color::from_rgb(0xFF, 0x4D, 0x9A),
        Color::from_rgb(0xFF, 0xC4, 0x00),
        Color::from_rgb(0x2E, 0xE6, 0xD6),
        Color::from_rgb(0x4D, 0x7C, 0xFF),
    ];
    match index % 8 {
        0 => token(Colors::ACCENT_PRIMARY),
        1 => token(Colors::ACCENT_SECONDARY),
        2 => token(Colors::ACCENT_RESONATOR),
        other => MORE[other - 3],
    }
}

fn token(color: Rgba) -> Color {
    Color::from_argb(color.a, color.r, color.g, color.b)
}

fn alpha(color: Color, a: f32) -> Color {
    color.with_a((a.clamp(0.0, 1.0) * 255.0) as u8)
}

fn state_color(row: &Row) -> Color {
    match row.state.as_str() {
        "running" => run_color(row.color),
        "pending" => AMBER,
        "succeeded" => GREEN,
        "failed" => token(Colors::DANGER),
        _ => token(Colors::TEXT_SECONDARY),
    }
}

/// Where things are. The click test and the drawing share it.
pub struct Layout {
    pub pool: Rect,
    pub runs: Rect,
    pub detail: Rect,
    /// Each visible row: the run's name and its rectangle.
    pub rows: Vec<(String, Rect)>,
    /// Each machine's box, with its kind.
    pub machines: Vec<(String, Rect)>,
    /// Each GPU's cell, in the order of `View::cells`.
    pub cells: Vec<Rect>,
    /// Where the pool panel's next line goes, under the last machine.
    pub under_cells: f32,
}

pub fn layout(view: &View, width: f32, height: f32) -> Layout {
    let top = HEADER;
    let bottom = height - MARGIN;
    let pool = Rect::from_ltrb(MARGIN, top, MARGIN + LEFT, bottom);
    let right = pool.right + GAP;
    let room = bottom - top;
    // The runs take what they need, up to a little over half.
    let wanted = TITLE + PAD + 28.0 + view.rows.len().max(1) as f32 * ROW + 12.0;
    let runs_height = wanted.min(room * 0.56).max(TITLE + PAD + 28.0 + ROW + 12.0);
    let runs = Rect::from_ltrb(right, top, width - MARGIN, top + runs_height);
    let detail = Rect::from_ltrb(right, runs.bottom + GAP, width - MARGIN, bottom);
    let first = runs.top + TITLE + PAD + 28.0;
    let fit = ((runs.bottom - 12.0 - first) / ROW).floor().max(0.0) as usize;
    let rows = view
        .rows
        .iter()
        .take(fit)
        .enumerate()
        .map(|(index, row)| {
            let y = first + index as f32 * ROW;
            (row.key(), Rect::from_ltrb(runs.left + 8.0, y, runs.right - 8.0, y + ROW))
        })
        .collect();
    // The cells, a box for each machine.
    let left = pool.left + PAD;
    let right_edge = pool.right - PAD;
    let mut y = pool.top + TITLE + 6.0 + DIAL + 58.0 + 14.0;
    let mut machines = Vec::new();
    let mut cells = Vec::new();
    for machine in &view.machines {
        for _ in 0..machine.count {
            let per_line = (((right_edge - left - 76.0) + CELL_GAP) / (CELL + CELL_GAP)).floor().max(1.0) as u32;
            let lines = machine.gpus.div_ceil(per_line).max(1);
            let box_height = lines as f32 * (CELL + CELL_GAP) - CELL_GAP + 16.0;
            machines.push((machine.kind.clone(), Rect::from_ltrb(left, y, right_edge, y + box_height)));
            for slot in 0..machine.gpus {
                cells.push(Rect::from_xywh(
                    left + 68.0 + (slot % per_line) as f32 * (CELL + CELL_GAP),
                    y + 8.0 + (slot / per_line) as f32 * (CELL + CELL_GAP),
                    CELL,
                    CELL,
                ));
            }
            y += box_height + 8.0;
        }
    }
    Layout { pool, runs, detail, rows, machines, cells, under_cells: y }
}

/// The run under a point, if any.
pub fn row_at(layout: &Layout, x: f32, y: f32) -> Option<&str> {
    layout
        .rows
        .iter()
        .find(|(_, rect)| x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom)
        .map(|(name, _)| name.as_str())
}

fn face(bold: bool) -> &'static Typeface {
    static REGULAR: OnceLock<Typeface> = OnceLock::new();
    static BOLD: OnceLock<Typeface> = OnceLock::new();
    let make = |weight: Weight| {
        let style = FontStyle::new(weight, Width::NORMAL, Slant::Upright);
        let manager = FontMgr::default();
        manager
            .match_family_style("Inter", style)
            .or_else(|| manager.match_family_style("Helvetica Neue", style))
            .or_else(|| manager.legacy_make_typeface("", style))
            .expect("a system typeface")
    };
    if bold {
        BOLD.get_or_init(|| make(Weight::BOLD))
    } else {
        REGULAR.get_or_init(|| make(Weight::MEDIUM))
    }
}

fn mono() -> &'static Typeface {
    static MONO: OnceLock<Typeface> = OnceLock::new();
    MONO.get_or_init(|| {
        let manager = FontMgr::default();
        manager
            .match_family_style("Menlo", FontStyle::normal())
            .or_else(|| manager.legacy_make_typeface("", FontStyle::normal()))
            .expect("a system typeface")
    })
}

fn fill(color: Color) -> Paint {
    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    paint.set_style(PaintStyle::Fill);
    paint.set_color(color);
    paint
}

fn stroke(color: Color, width: f32) -> Paint {
    let mut paint = fill(color);
    paint.set_style(PaintStyle::Stroke);
    paint.set_stroke_width(width);
    paint
}

/// A label. `y` is the baseline. Left-aligned text is ST-UI's
/// `TextLabel`. Its other alignments miss the edge by a few points, so
/// centred and right-aligned text is measured and set here.
fn label(canvas: &Canvas, text: &str, x: f32, y: f32, size: f32, color: Color, align: Alignment) {
    if matches!(align, Alignment::Left) {
        TextLabel::new(text, x, y).with_color(color).with_font_size(size).draw(canvas);
        return;
    }
    let font = Font::from_typeface(face(false), size);
    let (width, _) = font.measure_str(text, None);
    let x = if matches!(align, Alignment::Center) { x - width / 2.0 } else { x - width };
    canvas.draw_str(text, (x, y), &font, &fill(color));
}

fn bold(canvas: &Canvas, text: &str, x: f32, y: f32, size: f32, color: Color) {
    TextLabel::new(text, x, y)
        .with_color(color)
        .with_font_size(size)
        .with_style(LabelStyle::Header)
        .draw(canvas);
}

/// Text in the fixed-width face. Returns its width.
fn fixed(canvas: &Canvas, text: &str, x: f32, y: f32, size: f32, color: Color, right: bool) -> f32 {
    let font = Font::from_typeface(mono(), size);
    let (width, _) = font.measure_str(text, None);
    let x = if right { x - width } else { x };
    canvas.draw_str(text, (x, y), &font, &fill(color));
    width
}

/// Capitals with space between them, as ST-UI's style guide sets headers.
fn tracked(canvas: &Canvas, text: &str, x: f32, y: f32, size: f32, gap: f32, color: Color, heavy: bool) -> f32 {
    let font = Font::from_typeface(face(heavy), size);
    let paint = fill(color);
    let mut at = x;
    for letter in text.chars() {
        let one = letter.to_string();
        canvas.draw_str(&one, (at, y), &font, &paint);
        at += font.measure_str(&one, None).0 + gap;
    }
    at - gap - x
}

fn panel(canvas: &Canvas, title: &str, bounds: Rect) {
    let mut panel = Panel::new(PanelType::Mixed, title.to_string());
    panel.style = PanelStyle {
        background_color: Color::from_argb(150, 20, 26, 32),
        border_color: Color::from_argb(150, 46, 58, 70),
        corner_radius: 10.0,
        padding: PAD,
        title_font_size: 13.0,
        title_color: token(Colors::TEXT_SECONDARY),
        ..PanelStyle::default()
    };
    panel.set_bounds(bounds);
    panel.draw(canvas);
}

/// One frame. `pulse` is 0 to 1 and brightens the busy cells.
pub fn draw(canvas: &Canvas, view: &View, width: f32, height: f32, pulse: f32) {
    background(canvas, width, height);
    header(canvas, view, width);
    if !view.loaded {
        waiting_for_cluster(canvas, view, width, height);
        return;
    }
    let layout = layout(view, width, height);
    pool(canvas, view, &layout, pulse);
    runs(canvas, view, &layout);
    detail(canvas, view, layout.detail);
    if view.error.is_some() {
        // The last picture, dimmed.
        canvas.draw_rect(
            Rect::from_ltrb(0.0, HEADER - 8.0, width, height),
            &fill(alpha(token(Colors::BACKGROUND), 0.55)),
        );
    }
}

fn background(canvas: &Canvas, width: f32, height: f32) {
    canvas.clear(token(Colors::BACKGROUND));
    let mut wash = Paint::default();
    wash.set_shader(gradient_shader::linear(
        (Point::new(0.0, 0.0), Point::new(width, height)),
        [Color::from_argb(255, 16, 23, 31), token(Colors::BACKGROUND), Color::from_argb(255, 10, 13, 17)].as_ref(),
        None,
        TileMode::Clamp,
        None,
        None,
    ));
    canvas.draw_rect(Rect::from_wh(width, height), &wash);
    // A soft light behind the title, in the primary accent.
    let mut glow = fill(alpha(token(Colors::ACCENT_PRIMARY), 0.10));
    glow.set_mask_filter(MaskFilter::blur(BlurStyle::Normal, 90.0, None));
    canvas.draw_circle((110.0, -20.0), 150.0, &glow);
    // The 8-point grid, barely there.
    let dot = fill(Color::from_argb(14, 255, 255, 255));
    let mut y = 16.0;
    while y < height {
        let mut x = 16.0;
        while x < width {
            canvas.draw_circle((x, y), 0.6, &dot);
            x += 24.0;
        }
        y += 24.0;
    }
}

fn header(canvas: &Canvas, view: &View, width: f32) {
    let base = 45.0;
    let accent = token(Colors::ACCENT_PRIMARY);
    canvas.draw_round_rect(Rect::from_xywh(MARGIN, 25.0, 4.0, 24.0), 2.0, 2.0, &fill(accent));
    let mark = tracked(canvas, "KLUGE", MARGIN + 16.0, base, 24.0, 7.0, token(Colors::TEXT_PRIMARY), true);
    let shape = if view.machines.is_empty() {
        "no pool".to_string()
    } else {
        view.machines
            .iter()
            .map(|machine| {
                let noun = if machine.count == 1 { "machine" } else { "machines" };
                format!("{} {noun} of {} {}", machine.count, machine.gpus, machine.kind)
            })
            .collect::<Vec<_>>()
            .join("  +  ")
    };
    label(canvas, &shape, MARGIN + 16.0 + mark + 22.0, base - 2.0, 13.0, token(Colors::TEXT_SECONDARY), Alignment::Left);

    let (color, words) = match (&view.error, view.loaded) {
        (Some(_), _) => (token(Colors::DANGER), "NOT ANSWERING"),
        (None, true) => (GREEN, "LIVE"),
        (None, false) => (token(Colors::TEXT_SECONDARY), "CONNECTING"),
    };
    let font = Font::from_typeface(face(true), 11.0);
    let mut span = 0.0;
    for letter in words.chars() {
        span += font.measure_str(letter.to_string(), None).0 + 2.5;
    }
    let x = width - MARGIN - span;
    tracked(canvas, words, x, base - 4.0, 11.0, 2.5, color, true);
    let mut halo = fill(alpha(color, 0.5));
    halo.set_mask_filter(MaskFilter::blur(BlurStyle::Normal, 5.0, None));
    canvas.draw_circle((x - 14.0, base - 8.0), 5.0, &halo);
    canvas.draw_circle((x - 14.0, base - 8.0), 3.5, &fill(color));
    if let Some(message) = &view.error {
        let first = message.lines().next().unwrap_or("");
        label(canvas, &clip_text(first, 70), x - 32.0, base - 4.0, 12.0, token(Colors::TEXT_SECONDARY), Alignment::Right);
    }
    canvas.draw_line(
        (MARGIN, HEADER - 12.0),
        (width - MARGIN, HEADER - 12.0),
        &stroke(Color::from_argb(60, 100, 120, 140), 1.0),
    );
}

fn clip_text(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        text.to_string()
    } else {
        let cut: String = text.chars().take(most.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}

fn waiting_for_cluster(canvas: &Canvas, view: &View, width: f32, height: f32) {
    let middle = height / 2.0;
    let words = if view.error.is_some() { "NO CLUSTER" } else { "READING THE CLUSTER" };
    let font = Font::from_typeface(face(true), 18.0);
    let mut span = 0.0;
    for letter in words.chars() {
        span += font.measure_str(letter.to_string(), None).0 + 5.0;
    }
    tracked(canvas, words, (width - span) / 2.0, middle - 8.0, 18.0, 5.0, token(Colors::TEXT_PRIMARY), true);
    let detail = match &view.error {
        Some(message) => message.lines().next().unwrap_or("").to_string(),
        None => "kluge load --json".to_string(),
    };
    label(canvas, &clip_text(&detail, 110), width / 2.0, middle + 22.0, 13.0, token(Colors::TEXT_SECONDARY), Alignment::Center);
    if view.error.is_some() {
        label(
            canvas,
            "The address is KLUGE_API, or the line in ~/.kluge/api.",
            width / 2.0,
            middle + 46.0,
            12.0,
            alpha(token(Colors::TEXT_SECONDARY), 0.7),
            Alignment::Center,
        );
    }
}

/// A dial: an ST-UI knob that shows a share and does not take the mouse.
/// The knob shows its value while it is hovered, so it is drawn hovered.
fn dial(canvas: &Canvas, title: &str, caption: &str, value: f32, color: Color, x: f32, y: f32, size: f32) {
    let tint = UiColor::new(color.r(), color.g(), color.b(), 255);
    let mut knob = VectorKnob::new(VectorKnobProps {
        value,
        default_value: value,
        size: KnobSize::Large,
        kind: KnobKind::Percentage,
        title: String::new(),
        enabled: true,
        arc_color: Some(tint),
        glow_color: Some(tint),
        indicator_color: Some(UiColor::new(232, 238, 244, 255)),
        ..VectorKnobProps::default()
    });
    knob.set_hover(true);
    let mut renderer = SkiaRenderer::new(canvas);
    knob.render(&mut renderer, UiRect::new(x, y, size, size));
    let middle = x + size / 2.0;
    let font = Font::from_typeface(face(true), 11.0);
    let mut span = 0.0;
    for letter in title.chars() {
        span += font.measure_str(letter.to_string(), None).0 + 3.0;
    }
    tracked(canvas, title, middle - (span - 3.0) / 2.0, y + size + 8.0, 11.0, 3.0, color, true);
    label(canvas, caption, middle, y + size + 26.0, 12.0, alpha(token(Colors::TEXT_SECONDARY), 0.9), Alignment::Center);
}

fn pool(canvas: &Canvas, view: &View, layout: &Layout, pulse: f32) {
    let bounds = layout.pool;
    panel(canvas, "POOL", bounds);
    let left = bounds.left + PAD;
    let right = bounds.right - PAD;
    let top = bounds.top + TITLE + 6.0;

    // The two dials.
    let space = (right - left - DIAL * 2.0) / 3.0;
    let total = view.total();
    dial(
        canvas,
        "BUSY",
        &format!("{} of {total} GPUs", view.busy),
        view.busy_share(),
        token(Colors::ACCENT_PRIMARY),
        left + space,
        top,
        DIAL,
    );
    dial(
        canvas,
        "MINE",
        &format!("{} of {total} GPUs", view.mine_running),
        view.mine_share(),
        token(Colors::ACCENT_RESONATOR),
        left + space * 2.0 + DIAL,
        top,
        DIAL,
    );

    // The cells, a box for each machine.
    tracked(canvas, "GPUS", left, top + DIAL + 58.0, 10.0, 2.0, alpha(token(Colors::TEXT_SECONDARY), 0.8), true);
    for (kind, group) in &layout.machines {
        canvas.draw_round_rect(*group, 8.0, 8.0, &fill(Color::from_argb(70, 10, 14, 18)));
        canvas.draw_round_rect(*group, 8.0, 8.0, &stroke(Color::from_argb(90, 46, 58, 70), 1.0));
        fixed(canvas, kind, left + 12.0, group.top + 8.0 + CELL / 2.0 + 4.0, 11.0, alpha(token(Colors::TEXT_SECONDARY), 0.9), false);
    }
    for (index, rect) in layout.cells.iter().enumerate() {
        draw_cell(canvas, view, view.cells.get(index).copied().unwrap_or(Cell::Free), *rect, pulse);
    }
    let mut y = layout.under_cells;

    // What is waiting: an outlined cell for each GPU asked for.
    let waiting = view.waiting();
    if !waiting.is_empty() {
        y += 18.0;
        tracked(canvas, "WAITING", left, y, 10.0, 2.0, alpha(token(Colors::TEXT_SECONDARY), 0.8), true);
        y += 12.0;
        let small = 18.0;
        let mut x = left;
        let mut drawn = 0;
        'all: for (index, gpus) in &waiting {
            let color = run_color(view.rows[*index].color);
            for _ in 0..*gpus {
                if x + small > right {
                    x = left;
                    y += small + 6.0;
                }
                if drawn >= 64 {
                    break 'all;
                }
                let ghost = Rect::from_xywh(x, y, small, small);
                canvas.draw_round_rect(ghost, 4.0, 4.0, &fill(alpha(color, 0.10)));
                let mut edge = stroke(alpha(color, 0.85), 1.2);
                edge.set_path_effect(PathEffect::dash(&[3.0, 2.5], 0.0));
                canvas.draw_round_rect(ghost, 4.0, 4.0, &edge);
                x += small + 6.0;
                drawn += 1;
            }
            x += 8.0;
        }
        y += small + 8.0;
    }

    // The numbers of `kluge load`, on the panel's floor.
    let floor = bounds.bottom - PAD;
    let _ = y;
    let tiles: [(&str, String, Color); 4] = [
        ("BUSY", view.busy.to_string(), token(Colors::ACCENT_PRIMARY)),
        ("FREE", view.free.to_string(), token(Colors::TEXT_PRIMARY)),
        ("HELD", view.held.to_string(), if view.held > 0 { AMBER } else { token(Colors::TEXT_PRIMARY) }),
        ("WAITING GPU·H", format!("{:.1}", view.waiting_gpu_hours), if view.waiting_gpu_hours > 0.0 { AMBER } else { token(Colors::TEXT_PRIMARY) }),
    ];
    canvas.draw_line((left, floor - 62.0), (right, floor - 62.0), &stroke(Color::from_argb(60, 100, 120, 140), 1.0));
    let step = (right - left) / 4.0;
    for (index, (name, value, color)) in tiles.iter().enumerate() {
        let x = left + step * index as f32;
        fixed(canvas, value, x, floor - 22.0, 26.0, *color, false);
        tracked(canvas, name, x, floor - 2.0, 9.0, 1.1, alpha(token(Colors::TEXT_SECONDARY), 0.85), true);
    }
}

/// The light around each busy cell, over what `draw` made. `amount` is
/// 0 to 1.
pub fn light(canvas: &Canvas, view: &View, width: f32, height: f32, pulse: f32) {
    if !view.loaded || view.error.is_some() {
        return;
    }
    let layout = layout(view, width, height);
    for (index, rect) in layout.cells.iter().enumerate() {
        let Some(Cell::Busy(row)) = view.cells.get(index).copied() else { continue };
        let color = view.rows.get(row).map(|row| run_color(row.color)).unwrap_or(token(Colors::ACCENT_PRIMARY));
        let mut halo = stroke(alpha(color, 0.75 * pulse), 3.0);
        halo.set_mask_filter(MaskFilter::blur(BlurStyle::Normal, 5.0, None));
        canvas.draw_round_rect(rect.with_outset((1.0, 1.0)), 8.0, 8.0, &halo);
        canvas.draw_round_rect(*rect, 7.0, 7.0, &fill(Color::from_argb((26.0 * pulse) as u8, 255, 255, 255)));
    }
}

fn draw_cell(canvas: &Canvas, view: &View, cell: Cell, rect: Rect, pulse: f32) {
    match cell {
        Cell::Busy(index) => {
            let color = view.rows.get(index).map(|row| run_color(row.color)).unwrap_or(token(Colors::ACCENT_PRIMARY));
            let mut halo = fill(alpha(color, 0.30 + 0.30 * pulse));
            halo.set_mask_filter(MaskFilter::blur(BlurStyle::Normal, 7.0, None));
            canvas.draw_round_rect(rect, 7.0, 7.0, &halo);
            let mut body = Paint::default();
            body.set_anti_alias(true);
            body.set_shader(gradient_shader::linear(
                (Point::new(rect.left, rect.top), Point::new(rect.left, rect.bottom)),
                [alpha(color, 0.95), alpha(color, 0.62)].as_ref(),
                None,
                TileMode::Clamp,
                None,
                None,
            ));
            canvas.draw_round_rect(rect, 7.0, 7.0, &body);
            let shine = Rect::from_ltrb(rect.left + 5.0, rect.top + 4.0, rect.right - 5.0, rect.top + 7.0);
            canvas.draw_round_rect(shine, 1.5, 1.5, &fill(Color::from_argb(70, 255, 255, 255)));
            canvas.draw_round_rect(rect, 7.0, 7.0, &stroke(alpha(color, 1.0), 1.0));
        }
        Cell::Held => {
            canvas.draw_round_rect(rect, 7.0, 7.0, &fill(alpha(AMBER, 0.10)));
            canvas.save();
            canvas.clip_rect(rect, None, Some(true));
            let hatch = stroke(alpha(AMBER, 0.35), 1.0);
            let mut offset = -rect.height();
            while offset < rect.width() {
                canvas.draw_line((rect.left + offset, rect.bottom), (rect.left + offset + rect.height(), rect.top), &hatch);
                offset += 7.0;
            }
            canvas.restore();
            let mut edge = stroke(alpha(AMBER, 0.9), 1.2);
            edge.set_path_effect(PathEffect::dash(&[4.0, 3.0], 0.0));
            canvas.draw_round_rect(rect, 7.0, 7.0, &edge);
        }
        Cell::Free => {
            canvas.draw_round_rect(rect, 7.0, 7.0, &fill(token(Colors::SURFACE_ALT)));
            canvas.draw_round_rect(rect, 7.0, 7.0, &stroke(Color::from_argb(150, 52, 64, 76), 1.0));
            canvas.draw_circle((rect.center_x(), rect.center_y()), 2.0, &fill(Color::from_argb(90, 90, 104, 118)));
        }
    }
}

fn pill(canvas: &Canvas, words: &str, x: f32, middle: f32, color: Color) -> f32 {
    let font = Font::from_typeface(face(true), 9.5);
    let mut span = 0.0;
    for letter in words.chars() {
        span += font.measure_str(letter.to_string(), None).0 + 1.4;
    }
    let width = span + 26.0;
    let rect = Rect::from_xywh(x, middle - 10.0, width, 20.0);
    canvas.draw_round_rect(rect, 10.0, 10.0, &fill(alpha(color, 0.14)));
    canvas.draw_round_rect(rect, 10.0, 10.0, &stroke(alpha(color, 0.45), 1.0));
    canvas.draw_circle((x + 10.0, middle), 3.0, &fill(color));
    tracked(canvas, words, x + 18.0, middle + 3.5, 9.5, 1.4, color, true);
    width
}

fn runs(canvas: &Canvas, view: &View, layout: &Layout) {
    let bounds = layout.runs;
    let count = view.rows.iter().filter(|row| row.live()).count();
    panel(canvas, "RUNS", bounds);
    let quiet = alpha(token(Colors::TEXT_SECONDARY), 0.8);
    let summary = format!("{count} live of {}", view.rows.len());
    label(canvas, &summary, bounds.right - PAD, bounds.top + PAD + 13.0, 12.0, quiet, Alignment::Right);

    let left = bounds.left + PAD;
    let right = bounds.right - PAD;
    let columns = [left + 14.0, left + 210.0, left + 356.0, left + 452.0, right];
    let head = bounds.top + TITLE + PAD + 12.0;
    tracked(canvas, "NAME", columns[0], head, 9.5, 1.6, quiet, true);
    tracked(canvas, "STATE", columns[1], head, 9.5, 1.6, quiet, true);
    tracked(canvas, "GPUS", columns[2], head, 9.5, 1.6, quiet, true);
    tracked(canvas, "AGE", columns[3], head, 9.5, 1.6, quiet, true);
    let font = Font::from_typeface(face(true), 9.5);
    let mut span = 0.0;
    for letter in "ESTIMATE".chars() {
        span += font.measure_str(letter.to_string(), None).0 + 1.6;
    }
    tracked(canvas, "ESTIMATE", columns[4] - span, head, 9.5, 1.6, quiet, true);

    if view.rows.is_empty() {
        label(canvas, "No runs. Submit one with `kluge run`.", left + 14.0, head + 34.0, 13.0, quiet, Alignment::Left);
        return;
    }
    for (name, rect) in &layout.rows {
        let Some(row) = view.rows.iter().find(|row| row.key() == *name) else { continue };
        let chosen = view.selected.as_deref() == Some(name.as_str());
        let middle = rect.center_y();
        let color = run_color(row.color);
        if chosen {
            let inner = Rect::from_ltrb(rect.left + 4.0, rect.top + 2.0, rect.right - 4.0, rect.bottom - 2.0);
            canvas.draw_round_rect(inner, 7.0, 7.0, &fill(Color::from_argb(46, 120, 160, 200)));
            canvas.draw_round_rect(inner, 7.0, 7.0, &stroke(Color::from_argb(70, 120, 170, 210), 1.0));
        }
        let ink = if row.live() { token(Colors::TEXT_PRIMARY) } else { alpha(token(Colors::TEXT_SECONDARY), 0.85) };
        let chip = if row.live() { color } else { alpha(color, 0.35) };
        canvas.draw_round_rect(Rect::from_xywh(columns[0] - 12.0, middle - 8.0, 4.0, 16.0), 2.0, 2.0, &fill(chip));
        let words = clip_text(row.title(), if row.number == 0 { 22 } else { 17 });
        if row.live() {
            bold(canvas, &words, columns[0], middle + 5.0, 14.0, ink);
        } else {
            label(canvas, &words, columns[0], middle + 5.0, 14.0, ink, Alignment::Left);
        }
        if row.number > 0 {
            let (width, _) = Font::from_typeface(face(row.live()), 14.0).measure_str(&words, None);
            fixed(canvas, &format!("#{}", row.number), columns[0] + width + 8.0, middle + 4.5, 11.0, quiet, false);
        }
        pill(canvas, &row.state.to_uppercase(), columns[1], middle, if row.live() { state_color(row) } else { alpha(state_color(row), 0.75) });
        let width = fixed(canvas, &row.gpus.to_string(), columns[2], middle + 5.0, 14.0, ink, false);
        if row.across > 1 {
            let shape = format!("{}×{}", row.gpus / row.across, row.across);
            fixed(canvas, &shape, columns[2] + width + 8.0, middle + 4.0, 11.0, quiet, false);
        }
        fixed(canvas, &age_text(row.age), columns[3], middle + 5.0, 13.0, ink, false);
        let estimate = match (row.running(), row.waiting(), row.start_hours, row.completion_hours) {
            (true, _, _, Some(left)) => Some((format!("ends {}", wait_text(left)), quiet)),
            (_, true, Some(start), _) => Some((format!("starts {}", wait_text(start)), AMBER)),
            _ => None,
        };
        if let Some((words, tone)) = estimate {
            label(canvas, &words, columns[4], middle + 5.0, 12.5, tone, Alignment::Right);
        }
    }
    let hidden = view.rows.len().saturating_sub(layout.rows.len());
    if hidden > 0 {
        label(canvas, &format!("and {hidden} more"), right, bounds.bottom - 8.0, 11.0, quiet, Alignment::Right);
    }
}

fn detail(canvas: &Canvas, view: &View, bounds: Rect) {
    let Some(row) = view.selected_row() else {
        panel(canvas, "RUN", bounds);
        return;
    };
    let words = if row.number == 0 { row.title().to_uppercase() } else { format!("{} #{}", row.title().to_uppercase(), row.number) };
    panel(canvas, &words, bounds);
    let left = bounds.left + PAD;
    let right = bounds.right - PAD;
    let title = Font::from_typeface(face(true), 13.0);
    let after = left + title.measure_str(&words, None).0 + 14.0;
    pill(canvas, &row.state.to_uppercase(), after, bounds.top + PAD + 8.5, state_color(row));

    let shape = if row.across > 1 {
        format!("{} GPUs, {} on each of {} machines", row.gpus, row.gpus / row.across, row.across)
    } else if row.gpus == 1 {
        "1 GPU on one machine".to_string()
    } else {
        format!("{} GPUs on one machine", row.gpus)
    };
    let quiet = alpha(token(Colors::TEXT_SECONDARY), 0.85);
    label(canvas, &shape, right, bounds.top + PAD + 13.0, 12.0, quiet, Alignment::Right);

    let mut y = bounds.top + TITLE + 20.0;
    if !row.explain.is_empty() {
        let tone = if row.waiting() { AMBER } else { token(Colors::TEXT_SECONDARY) };
        canvas.draw_round_rect(Rect::from_xywh(left, y - 12.0, 3.0, 16.0), 1.5, 1.5, &fill(tone));
        let most = ((right - left - 14.0) / 6.6) as usize;
        for (index, line) in wrap(&row.explain, most).iter().take(2).enumerate() {
            label(canvas, line, left + 12.0, y + index as f32 * 17.0, 12.5, alpha(tone, 0.95), Alignment::Left);
        }
        y += 17.0 * wrap(&row.explain, most).len().min(2) as f32 + 8.0;
    }

    // The log, in a well.
    let well = Rect::from_ltrb(left, y, right, bounds.bottom - PAD);
    if well.height() < 30.0 {
        return;
    }
    canvas.draw_round_rect(well, 8.0, 8.0, &fill(Color::from_argb(150, 8, 11, 14)));
    canvas.draw_round_rect(well, 8.0, 8.0, &stroke(Color::from_argb(110, 40, 50, 60), 1.0));
    let size = 12.0;
    let step = 17.0;
    let fit = ((well.height() - 20.0) / step).floor().max(1.0) as usize;
    let most = ((well.width() - 28.0) / 7.25) as usize;
    let lines: Vec<&str> = view.log.lines().collect();
    if lines.is_empty() {
        let words = if row.waiting() { "No log yet. The run has not started." } else { "No log." };
        fixed(canvas, words, well.left + 14.0, well.top + 26.0, size, alpha(token(Colors::TEXT_SECONDARY), 0.7), false);
        return;
    }
    canvas.save();
    canvas.clip_rect(well, None, Some(true));
    let shown = &lines[lines.len().saturating_sub(fit)..];
    let ink = run_color(row.color);
    for (index, line) in shown.iter().enumerate() {
        let newest = index + 1 == shown.len();
        let tone = if newest { token(Colors::TEXT_PRIMARY) } else { alpha(token(Colors::TEXT_PRIMARY), 0.62) };
        let base = well.top + 22.0 + index as f32 * step;
        if newest && row.running() {
            canvas.draw_round_rect(Rect::from_xywh(well.left + 6.0, base - 11.0, 2.5, 14.0), 1.0, 1.0, &fill(ink));
        }
        fixed(canvas, &clip_text(line, most), well.left + 14.0, base, size, tone, false);
    }
    canvas.restore();
}

/// Break a line at spaces so each piece is at most `most` characters.
fn wrap(text: &str, most: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let last = lines.last_mut().expect("one line");
        if !last.is_empty() && last.chars().count() + 1 + word.chars().count() > most {
            lines.push(word.to_string());
        } else {
            if !last.is_empty() {
                last.push(' ');
            }
            last.push_str(word);
        }
    }
    lines
}
