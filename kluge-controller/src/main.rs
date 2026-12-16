use kluge_check::{lex, resolve, AdmitView, FsView};
use kluge_controller::{mint_webhook, open_on, open_tls, Run};

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    if words.first().map(String::as_str) == Some("user") {
        let base = std::env::var("KLUGE_APISERVER").unwrap_or_else(|_| "127.0.0.1:8001".to_string());
        let (code, text) = kluge_controller::user_command(&base, &words[1..]);
        if code == 0 {
            print!("{text}");
        } else {
            eprint!("{text}");
        }
        std::process::exit(code);
    }
    let bind = std::env::var("KLUGE_LISTEN").unwrap_or_else(|_| "0.0.0.0:8080".to_string());
    let root = std::env::var("KLUGE_TEAM_ROOT").unwrap_or_else(|_| "/".to_string());
    let wall = std::env::var("KLUGE_TEAM_MAX_WALL").unwrap_or_else(|_| "8h".to_string());
    let digest = std::env::var("KLUGE_IMAGE_REQUIRE_DIGEST").unwrap_or_default() == "true";
    let allow = std::env::var("KLUGE_IMAGE_ALLOW").unwrap_or_default();
    let allow: Vec<String> = if allow.is_empty() {
        vec![String::new()]
    } else {
        allow.split(',').map(|item| item.to_string()).collect()
    };
    let teams = std::env::var("KLUGE_TEAMS").unwrap_or_default();
    let teams: Vec<String> = teams
        .split(',')
        .filter(|item| !item.is_empty())
        .map(|item| item.to_string())
        .collect();
    let spec = resolve(&[], &lex("run kluge\nfor 1h\n").expect("context"), &[])
        .expect("context");
    let nodes = match (std::env::var("KLUGE_NODES"), std::env::var("KLUGE_PODS")) {
        (Ok(node_path), Ok(pod_path)) => {
            let node_list = std::fs::read_to_string(node_path).unwrap_or_else(|_| "{\"items\":[]}".into());
            let pod_list = std::fs::read_to_string(pod_path).unwrap_or_else(|_| "{\"items\":[]}".into());
            kluge_check::nodes_from(&node_list, &pod_list).unwrap_or_default()
        }
        _ => Vec::new(),
    };
    let context = Run {
        spec,
        view: AdmitView {
            allow,
            require_digest: digest,
            pull_ok: true,
            teams,
            caller: Some("kluge".to_string()),
            max_wall_secs: wall_seconds(&wall),
        },
        nodes,
        quota: kluge_controller::team_quota(std::env::var("KLUGE_TEAM_MAX_GPUS").ok().as_deref()),
        fs: FsView {
            root,
            existing: Vec::new(),
            links: Vec::new(),
        },
    };
    let material = mint_webhook();
    println!("{}", material.ca_bundle);
    let handle = open_on(&bind, context).expect("listen");
    {
        let mut state = handle.state.lock().expect("state");
        // A name this binary does not know must not leave the API open.
        state.accounts = match std::env::var("KLUGE_AUTH_PROVIDER").unwrap_or_default().as_str() {
            "" => None,
            "local" => Some(kluge_controller::Accounts::default()),
            other => panic!("auth.provider {other} is not built. Use local, or empty for no accounts"),
        };
        if state.accounts.is_some() {
            if let Err(why) = kluge_controller::close_root(std::path::Path::new(&state.context.fs.root)) {
                // Nobody's home can be made, so every run is refused.
                eprintln!("{why}");
            }
        }
        if let Ok(claim) = std::env::var("KLUGE_TEAM_CLAIM") {
            state.cluster.site.claim = claim;
        }
        if let Ok(memory) = std::env::var("KLUGE_TEAM_MEMORY") {
            state.cluster.site.memory = memory;
        }
        if std::env::var("KLUGE_VOLUME_CACHE").as_deref() == Ok("team") {
            let spill = std::env::var("KLUGE_VOLUME_SPILL").unwrap_or_else(|_| "1Gi".to_string());
            let spill = kluge_controller::spill_bytes(&spill).expect("volume.spill");
            let root = std::path::PathBuf::from(&state.context.fs.root);
            state.store = Some(std::sync::Arc::new(kluge_controller::TeamStore::open(&root, spill)));
        }
    }
    let webhook = std::env::var("KLUGE_WEBHOOK_LISTEN").unwrap_or_else(|_| "0.0.0.0:8443".to_string());
    open_tls(&webhook, &material, std::sync::Arc::clone(&handle.state)).expect("webhook");
    if let Ok(base) = std::env::var("KLUGE_APISERVER") {
        handle.state.lock().expect("state").apiserver = Some(base);
        let state = std::sync::Arc::clone(&handle.state);
        let bundle = material.ca_bundle.clone();
        let mut patched = false;
        std::thread::spawn(move || loop {
            if !patched {
                let base = state.lock().expect("state").apiserver.clone();
                if let Some(base) = base {
                    patched = kluge_controller::patch_webhook(&base, &bundle).is_ok();
                }
            }
            let base = state.lock().expect("state").apiserver.clone();
            if let Some(base) = base {
                let mut guard = state.lock().expect("state");
                let _ = kluge_controller::poll_once(&base, &mut guard);
            }
            std::thread::sleep(std::time::Duration::from_secs(2));
        });
    }
    println!("{}", handle.addr);
    std::thread::park();
}

fn wall_seconds(value: &str) -> u64 {
    value
        .strip_suffix('h')
        .and_then(|hours| hours.parse::<u64>().ok())
        .map(|hours| hours * 3600)
        .unwrap_or(8 * 3600)
}
