fn main() {
    install_sigint();
    let args: Vec<String> = std::env::args().collect();
    let home = std::env::var("HOME").ok().map(std::path::PathBuf::from);
    let api = kluge_cli::api_address(std::env::var("KLUGE_API").ok(), home.as_deref());
    let mut out = Terminal { ended: true };
    let code = kluge_cli::main_stream(
        &args,
        api.as_deref(),
        &mut kluge_cli::Stream {
            out: &mut out,
            stop: &|| INTERRUPTED.load(std::sync::atomic::Ordering::SeqCst),
            pause: std::time::Duration::from_secs(1),
        },
    );
    if !out.ended {
        println!();
    }
    std::process::exit(code);
}

/// Stdout, remembering whether the last byte ended a line.
struct Terminal {
    ended: bool,
}

impl std::io::Write for Terminal {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if let Some(last) = bytes.last() {
            self.ended = *last == b'\n';
        }
        std::io::Write::write_all(&mut std::io::stdout(), bytes)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        std::io::Write::flush(&mut std::io::stdout())
    }
}

static INTERRUPTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

extern "C" fn handle_sigint(_: i32) {
    INTERRUPTED.store(true, std::sync::atomic::Ordering::SeqCst);
}

fn install_sigint() {
    unsafe {
        signal(2, handle_sigint as usize);
    }
}

unsafe extern "C" {
    fn signal(signum: i32, handler: usize) -> usize;
}
