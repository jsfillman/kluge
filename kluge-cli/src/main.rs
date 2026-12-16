fn main() {
    install_sigint();
    let args: Vec<String> = std::env::args().collect();
    let home = std::env::var("HOME").ok().map(std::path::PathBuf::from);
    let api = kluge_cli::api_address(std::env::var("KLUGE_API").ok(), home.as_deref());
    if args.get(1).map(String::as_str) == Some("login") {
        let (code, text) = kluge_cli::login(api.as_deref(), &home.unwrap_or_default(), &read_token());
        println!("{text}");
        std::process::exit(code);
    }
    let api = api.map(|api| kluge_cli::signed_in(&api, std::env::var("KLUGE_TOKEN").ok(), home.as_deref()));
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

/// One line of standard input. A terminal does not show it.
fn read_token() -> String {
    use std::io::IsTerminal;
    let echo = |mode: &str| {
        let _ = std::process::Command::new("stty").arg(mode).status();
    };
    let terminal = std::io::stdin().is_terminal();
    if terminal {
        eprint!("token: ");
        echo("-echo");
    }
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    if terminal {
        echo("echo");
        eprintln!();
    }
    line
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
