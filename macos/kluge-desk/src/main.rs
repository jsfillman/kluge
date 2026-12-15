//! kluge-desk: the load window.
//!
//!   kluge-desk                          open the window
//!   kluge-desk --png FILE               draw one frame into FILE and exit
//!   kluge-desk --data FILE [--log FILE] read the JSON, and the log, from files
//!   kluge-desk --kluge PATH             the `kluge` to run, when it is not beside this file
//!
//! It runs `kluge load --json` and `kluge logs NAME` and draws what they
//! print. It makes no request of its own and changes no run.

use kluge_desk::{draw, model::View};
use skia_safe::{surfaces, ImageInfo};
use softbuffer::{Context, Surface};
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use winit::{
    dpi::LogicalSize,
    event::{ElementState, Event, MouseButton, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::WindowBuilder,
};

struct Options {
    png: Option<PathBuf>,
    data: Option<PathBuf>,
    log: Option<PathBuf>,
    kluge: PathBuf,
    scale: f32,
}

fn options() -> Result<Options, String> {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("kluge")))
        .unwrap_or_else(|| PathBuf::from("kluge"));
    let mut options = Options { png: None, data: None, log: None, kluge: beside, scale: 2.0 };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value"));
        match arg.as_str() {
            "--png" => options.png = Some(PathBuf::from(value("--png")?)),
            "--data" => options.data = Some(PathBuf::from(value("--data")?)),
            "--log" => options.log = Some(PathBuf::from(value("--log")?)),
            "--kluge" => options.kluge = PathBuf::from(value("--kluge")?),
            "--scale" => options.scale = value("--scale")?.parse().map_err(|_| "--scale needs a number".to_string())?,
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(options)
}

/// What a command printed, or what it said when it failed.
fn run(kluge: &PathBuf, args: &[&str]) -> Result<String, String> {
    let out = Command::new(kluge)
        .args(args)
        .output()
        .map_err(|err| format!("{}: {err}", kluge.display()))?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    if out.status.success() {
        Ok(text)
    } else if text.trim().is_empty() {
        Err(String::from_utf8_lossy(&out.stderr).to_string())
    } else {
        Err(text)
    }
}

/// One read: the load, then the selected run's log.
fn read(options: &Options, view: &mut View) {
    let load = match &options.data {
        Some(path) => std::fs::read_to_string(path).map_err(|err| format!("{}: {err}", path.display())),
        None => run(&options.kluge, &["load", "--json"]),
    };
    view.read(load.as_deref().map_err(String::as_str));
    let Some(name) = view.selected.clone() else { return };
    let log = match (&options.log, &options.data) {
        (Some(path), _) => std::fs::read_to_string(path).ok(),
        (None, Some(_)) => None,
        (None, None) => run(&options.kluge, &["logs", &name]).ok(),
    };
    if let Some(log) = log {
        view.log = log;
    }
}

fn main() {
    let options = match options() {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    if let Some(path) = &options.png {
        let mut view = View::default();
        read(&options, &mut view);
        let Some(bytes) = kluge_desk::png(&view, options.scale) else {
            eprintln!("could not draw");
            std::process::exit(1);
        };
        if let Err(err) = std::fs::write(path, bytes) {
            eprintln!("{}: {err}", path.display());
            std::process::exit(1);
        }
        return;
    }
    window(options);
}

fn window(options: Options) {
    let event_loop = EventLoopBuilder::<()>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("Kluge")
        .with_inner_size(LogicalSize::new(draw::WIDTH as f64, draw::HEIGHT as f64))
        .with_min_inner_size(LogicalSize::new(980.0, 640.0))
        .build(&event_loop)
        .expect("a window");
    let context = unsafe { Context::new(&window) }.expect("a display");
    let mut surface = unsafe { Surface::new(&context, &window) }.expect("a surface");

    // The reader thread owns the reads. The window owns the picture.
    let view = Arc::new(Mutex::new(View::default()));
    let options = Arc::new(options);
    let wake = event_loop.create_proxy();
    let (nudge, nudged) = std::sync::mpsc::channel::<()>();
    {
        let view = Arc::clone(&view);
        let options = Arc::clone(&options);
        std::thread::spawn(move || loop {
            let mut next = view.lock().expect("view").clone();
            read(&options, &mut next);
            {
                let mut shared = view.lock().expect("view");
                // A click may have moved the selection while this read ran.
                if shared.selected != next.selected && shared.selected.is_some() {
                    let chosen = shared.selected.clone();
                    next.selected = chosen;
                    next.log.clear();
                }
                *shared = next;
            }
            let _ = wake.send_event(());
            // Every two seconds, or at once after a click.
            let _ = nudged.recv_timeout(Duration::from_secs(2));
        });
    }

    let mut cursor = (0.0f32, 0.0f32);
    event_loop.run(move |event, _, control_flow| {
        // The window sleeps until a read, a click, or a resize wakes it.
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent { event, .. } => match event {
                WindowEvent::CloseRequested => *control_flow = ControlFlow::Exit,
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => window.request_redraw(),
                WindowEvent::CursorMoved { position, .. } => {
                    let scale = window.scale_factor() as f32;
                    cursor = (position.x as f32 / scale, position.y as f32 / scale);
                }
                WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                    let size = window.inner_size();
                    let scale = window.scale_factor() as f32;
                    let mut shared = view.lock().expect("view");
                    let layout = draw::layout(&shared, size.width as f32 / scale, size.height as f32 / scale);
                    let name = draw::row_at(&layout, cursor.0, cursor.1).map(str::to_string);
                    // Selecting is the only thing a click does.
                    if let Some(name) = name {
                        if shared.select(&name) {
                            let _ = nudge.send(());
                            window.request_redraw();
                        }
                    }
                }
                _ => {}
            },
            Event::UserEvent(()) => window.request_redraw(),
            Event::RedrawRequested(_) => {
                let size = window.inner_size();
                let (Some(width), Some(height)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
                    return;
                };
                let scale = window.scale_factor() as f32;
                if surface.resize(width, height).is_err() {
                    return;
                }
                let Ok(mut buffer) = surface.buffer_mut() else { return };
                {
                    // Skia draws straight into the window's pixels. Its
                    // native 32-bit order here is the 0RGB the window wants.
                    let bytes = unsafe {
                        std::slice::from_raw_parts_mut(buffer.as_mut_ptr() as *mut u8, buffer.len() * 4)
                    };
                    let info = ImageInfo::new_n32_premul((size.width as i32, size.height as i32), None);
                    let Some(mut onto) = surfaces::wrap_pixels(&info, bytes, size.width as usize * 4, None) else {
                        return;
                    };
                    let shared = view.lock().expect("view");
                    kluge_desk::frame(onto.canvas(), &shared, size.width as f32 / scale, size.height as f32 / scale, scale);
                }
                let _ = buffer.present();
            }
            _ => {}
        }
    });
}
