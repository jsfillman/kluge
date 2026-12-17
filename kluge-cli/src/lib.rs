mod mount;
pub use mount::{Entry, Fetch, MountTree};

use kluge_check::{lex, match_phrase, match_verb, read_sbatch, resolve, Match, Phrase, Spec};

#[derive(Debug, PartialEq, Eq)]
pub struct Screen {
    pub rows: Vec<String>,
    pub explain: String,
    pub outputs: Vec<String>,
}

pub struct Menu {
    pub screen: Screen,
    pub selected: Option<usize>,
}

impl Menu {
    pub fn from_screen(screen: Screen) -> Self {
        let selected = if screen.rows.len() == 1 { Some(0) } else { None };
        Self { screen, selected }
    }

    pub fn choose(&mut self, index: usize) -> bool {
        if index < self.screen.rows.len() {
            self.selected = Some(index);
            true
        } else {
            false
        }
    }

    pub fn render(&self) -> String {
        let mut lines = vec![format!("kluge {}", self.screen.rows.len())];
        for (index, row) in self.screen.rows.iter().enumerate() {
            let mark = if self.selected == Some(index) { "* " } else { "  " };
            lines.push(format!("{mark}{row}"));
            if self.selected == Some(index) {
                if !self.screen.explain.is_empty() {
                    lines.push(format!("  {}", self.screen.explain));
                }
                for output in &self.screen.outputs {
                    lines.push(format!("  {output}"));
                }
            }
        }
        lines.join("\n")
    }
}

pub fn menu_from_json(text: &str) -> Result<Menu, String> {
    let value: serde_json::Value = serde_json::from_str(text).map_err(|err| err.to_string())?;
    let rows = value["rows"]
        .as_array()
        .ok_or_else(|| "rows is missing".to_string())?
        .iter()
        .filter_map(|item| item.as_str().map(str::to_string))
        .collect();
    let files = value["files"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let screen = screen_from(
        rows,
        value["explain"].as_str().unwrap_or(""),
        value["into"].as_str().unwrap_or(""),
        &files,
    );
    Ok(Menu::from_screen(screen))
}

pub fn screen_from(rows: Vec<String>, explain: &str, into: &str, files: &[String]) -> Screen {
    let (outputs, _) = kluge_check::select_outputs(into, files);
    Screen {
        rows,
        explain: explain.to_string(),
        outputs,
    }
}

pub struct WatchModel {
    pub rows: Vec<String>,
    records: Vec<StatusRow>,
    explain: String,
    pub detached: bool,
    pub cancelled: bool,
}

impl WatchModel {
    pub fn new(rows: Vec<String>) -> Self {
        Self {
            rows,
            records: Vec::new(),
            explain: String::new(),
            detached: false,
            cancelled: false,
        }
    }
    pub fn from_columns(rows: &[(&str, &str, u64, u64)], explain: &str) -> Self {
        let records = rows
            .iter()
            .map(|(name, state, gpus, age)| StatusRow {
                number: 0,
                name: (*name).to_string(),
                state: (*state).to_string(),
                gpus: *gpus,
                age: *age,
                explain: explain.to_string(),
            })
            .collect::<Vec<_>>();
        let names = records.iter().map(|row| row.name.clone()).collect();
        Self {
            rows: names,
            records,
            explain: explain.to_string(),
            detached: false,
            cancelled: false,
        }
    }
    pub fn press_q(&mut self) {
        self.detached = true;
    }
    pub fn render(&self) -> String {
        if self.records.is_empty() {
            return self.rows.join("\n");
        }
        let mut out = status_table(&self.records);
        if !self.explain.is_empty() {
            out.push('\n');
            out.push_str(&self.explain);
        }
        out
    }
}

pub fn complete(
    previous: &[String],
    files: &[String],
    gpus: &[String],
    runs: &[String],
    counts: &[String],
) -> Vec<String> {
    let last = previous.last().map(String::as_str).unwrap_or("");
    if previous.len() <= 1 {
        return kluge_check::VERBS
            .iter()
            .map(|verb| (*verb).to_string())
            .collect();
    }
    if previous.len() >= 2 {
        let before = &previous[previous.len() - 2];
        if matches!(match_phrase(before), Match::One("on"))
            && !matches!(match_phrase(last), Match::One("on"))
        {
            return gpus.to_vec();
        }
    }
    match match_verb(last) {
        Match::One("run") => files
            .iter()
            .filter(|file| {
                file.ends_with(".py")
                    || file.ends_with(".sh")
                    || file.ends_with(".kluge")
                    || file.ends_with(".sbatch")
            })
            .cloned()
            .collect(),
        Match::One("logs")
        | Match::One("cancel")
        | Match::One("attach")
        | Match::One("explain") => runs.to_vec(),
        _ => match match_phrase(last) {
            Match::One("on") => {
                let mut offered = counts.to_vec();
                offered.extend(gpus.iter().cloned());
                offered
            }
            Match::One("across") => counts.to_vec(),
            Match::One("for") => ["30m", "6h", "6 hours"]
                .into_iter()
                .map(str::to_string)
                .collect(),
            Match::One("name") => runs.to_vec(),
            _ => Vec::new(),
        },
    }
}

pub fn completion_script(shell: &str) -> String {
    let words = match shell {
        "zsh" => "kluge complete ${words}",
        "fish" => "kluge complete (commandline -opc)",
        _ => "kluge complete \"${COMP_WORDS[@]}\"",
    };
    format!("# kluge completion for {shell}\n{words}\n")
}

/// A run the cluster took.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Submitted {
    pub name: String,
    /// 0 when the API gave no number.
    pub number: u64,
    /// The unfinished runs that already had the name.
    pub also: Vec<u64>,
}

impl Submitted {
    /// What names this run and no other in a path.
    fn key(&self) -> String {
        if self.number == 0 { self.name.clone() } else { self.number.to_string() }
    }

    fn lines(&self) -> String {
        let mut out = format!("{}\n", kluge_check::run_label(&self.name, self.number));
        for other in &self.also {
            out.push_str(&format!("{} has not finished\n", kluge_check::run_label(&self.name, *other)));
        }
        out
    }
}

pub trait CheckClient {
    fn check(&self, spec: &Spec) -> Result<Vec<kluge_check::Diagnostic>, String>;
    fn submit(&self, spec: &Spec) -> Result<Submitted, String> {
        Ok(Submitted {
            name: spec.name.clone().unwrap_or_else(|| "run".to_string()),
            ..Submitted::default()
        })
    }
    /// The machines the cluster reports. Empty when it is not known.
    fn pool(&self) -> Vec<kluge_check::PoolMachine> {
        Vec::new()
    }
    fn list(&self) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }
    fn logs(&self, _name: &str) -> Result<String, String> {
        Ok(String::new())
    }
    fn cancel(&self, _name: &str) -> Result<(), String> {
        Ok(())
    }
    fn explain(&self, name: &str) -> Result<kluge_check::Diagnostic, String> {
        Err(format!("unknown run {name}"))
    }
    fn attach(&self, name: &str) -> Result<String, String> {
        Ok(format!("pod/{name}"))
    }
}

pub struct LogFollow {
    pub stop: bool,
    pub cancelled: bool,
}

pub fn on_interrupt(follow: &mut LogFollow) {
    follow.stop = true;
}

pub fn follow_log(
    fetch: &mut dyn FnMut(&mut LogFollow) -> Option<String>,
    follow: &mut LogFollow,
) -> String {
    let mut out = String::new();
    if let Some(chunk) = fetch(follow) {
        out.push_str(&chunk);
    }
    while !follow.stop {
        match fetch(follow) {
            Some(chunk) if !chunk.is_empty() && !follow.stop => out.push_str(&chunk),
            _ => break,
        }
    }
    out
}

pub fn install_completion(home: &std::path::Path) -> std::io::Result<()> {
    let dir = home.join(".kluge");
    std::fs::create_dir_all(&dir)?;
    for shell in ["bash", "zsh", "fish"] {
        std::fs::write(
            dir.join(format!("completion.{shell}")),
            completion_script(shell),
        )?;
    }
    Ok(())
}

/// Where a command's output goes, and how its log stream is paced and stopped.
pub struct Stream<'a> {
    pub out: &'a mut dyn std::io::Write,
    pub stop: &'a dyn Fn() -> bool,
    pub pause: std::time::Duration,
}

pub fn main_stream(args: &[String], api: Option<&str>, stream: &mut Stream) -> i32 {
    let flags = read_flags(args);
    let verb = flags.positional.get(1).map(String::as_str).unwrap_or("");
    let (code, text, submitted) = if matches!(match_verb(verb), Match::One("run")) {
        match api {
            Some(base) => {
                let (code, text, run) = run_with(args, Some(&HttpClient { base }));
                (code, text, run.filter(|_| !flags.json).map(|run| (base, run.key())))
            }
            None => {
                let (code, text, _) = run_with(args, None);
                (code, text, None)
            }
        }
    } else {
        let (code, text) = main_buffered(args, api);
        (code, text, None)
    };
    let _ = stream.out.write_all(text.as_bytes());
    match submitted {
        Some((base, key)) => stream_run(base, &key, stream),
        None => code,
    }
}

/// The address of the API: `KLUGE_API`, or else the line in `~/.kluge/api`.
pub fn api_address(env: Option<String>, home: Option<&std::path::Path>) -> Option<String> {
    if let Some(address) = env.filter(|value| !value.trim().is_empty()) {
        return Some(address);
    }
    let text = std::fs::read_to_string(home?.join(".kluge/api")).ok()?;
    let line = text.lines().next()?.trim();
    if line.is_empty() {
        None
    } else {
        Some(line.to_string())
    }
}

/// The address with the caller's token in front, `TOKEN@HOST`, which is how
/// every client here takes it. `KLUGE_TOKEN`, or else `~/.kluge/token`.
pub fn signed_in(api: &str, env: Option<String>, home: Option<&std::path::Path>) -> String {
    let token = env
        .filter(|value| !value.trim().is_empty())
        .or_else(|| std::fs::read_to_string(home?.join(".kluge/token")).ok())
        .map(|text| text.trim().to_string())
        .filter(|token| plain_token(token));
    match token {
        Some(token) => format!("{token}@{}", api.trim_start_matches("http://")),
        None => api.to_string(),
    }
}

/// A token goes into a header, so nothing that could end the line.
fn plain_token(token: &str) -> bool {
    !token.is_empty() && token.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// `kluge login`: keep a token, once the API says whose it is.
pub fn login(api: Option<&str>, home: &std::path::Path, input: &str) -> (i32, String) {
    let Some(api) = api else {
        return (1, "login needs a cluster".to_string());
    };
    let token = input.trim();
    if !plain_token(token) {
        return (1, "that is not a token. An admin makes one with `kluge-controller user add`".to_string());
    }
    let user = match api_text(&signed_in(api, Some(token.to_string()), None), "GET", "/whoami", "") {
        (0, body) => serde_json::from_str::<serde_json::Value>(&body)
            .ok()
            .and_then(|value| value["user"].as_str().map(str::to_string)),
        (_, why) if why.starts_with("401") => return (1, "the cluster does not know that token".to_string()),
        other => return other,
    };
    let Some(user) = user else {
        return (1, "the cluster did not say who that is".to_string());
    };
    match keep_token(home, token) {
        Ok(()) => (0, format!("signed in as {user}")),
        Err(err) => (1, err.to_string()),
    }
}

/// Written beside the old one and renamed, so it is never open to others.
fn keep_token(home: &std::path::Path, token: &str) -> std::io::Result<()> {
    use std::io::Write;
    let dir = home.join(".kluge");
    std::fs::create_dir_all(&dir)?;
    let part = dir.join("token.part");
    let _ = std::fs::remove_file(&part);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    writeln!(options.open(&part)?, "{token}")?;
    std::fs::rename(part, dir.join("token"))
}

struct Flags {
    dry_run: bool,
    json: bool,
    strict: bool,
    fix: bool,
    positional: Vec<String>,
}

fn read_flags(args: &[String]) -> Flags {
    let mut flags = Flags {
        dry_run: false,
        json: false,
        strict: false,
        fix: false,
        positional: Vec::new(),
    };
    for (index, arg) in args.iter().enumerate() {
        match arg.as_str() {
            _ if index == 0 => flags.positional.push(arg.clone()),
            "--dry-run" => flags.dry_run = true,
            "--json" => flags.json = true,
            "--strict" => flags.strict = true,
            "--fix" => flags.fix = true,
            "--yes" => {}
            _ => flags.positional.push(arg.clone()),
        }
    }
    flags
}

/// The API over HTTP.
struct HttpClient<'a> {
    base: &'a str,
}

impl CheckClient for HttpClient<'_> {
    fn check(&self, spec: &Spec) -> Result<Vec<kluge_check::Diagnostic>, String> {
        let body = serde_json::to_string(spec).map_err(|err| err.to_string())?;
        match api_call(self.base, "POST", "/check", &body)? {
            (200, response) => serde_json::from_str(&response).map_err(|err| err.to_string()),
            (status, response) => Err(format!("{status} {response}")),
        }
    }

    fn pool(&self) -> Vec<kluge_check::PoolMachine> {
        let Ok((200, body)) = api_call(self.base, "GET", "/pool", "") else {
            return Vec::new();
        };
        let number = |row: &serde_json::Value, key: &str| {
            row.get(key).and_then(|item| item.as_u64()).unwrap_or(0) as u32
        };
        serde_json::from_str::<Vec<serde_json::Value>>(&body)
            .unwrap_or_default()
            .iter()
            .map(|row| kluge_check::PoolMachine {
                kind: row.get("kind").and_then(|item| item.as_str()).unwrap_or("").to_string(),
                gpus: number(row, "gpus"),
                count: number(row, "count"),
            })
            .collect()
    }

    fn submit(&self, spec: &Spec) -> Result<Submitted, String> {
        let body = serde_json::to_string(spec).map_err(|err| err.to_string())?;
        match api_call(self.base, "POST", "/runs", &body)? {
            (200, response) => serde_json::from_str::<serde_json::Value>(&response)
                .ok()
                .and_then(|value| {
                    Some(Submitted {
                        name: value["name"].as_str()?.to_string(),
                        number: value["number"].as_u64().unwrap_or(0),
                        also: value["also"].as_array().into_iter().flatten().filter_map(|item| item.as_u64()).collect(),
                    })
                })
                .ok_or(response),
            (_, response) => Err(response),
        }
    }
}

/// The poll the spec describes: the state, then the whole log, and print
/// what is new. Ends with the run, or on a stop. Answers the exit code.
fn stream_run(base: &str, key: &str, stream: &mut Stream) -> i32 {
    let mut printed = 0;
    let mut mid_line = false;
    loop {
        // None when the API does not answer.
        let row = match api_text(base, "GET", "/runs", "") {
            (0, body) => serde_json::from_str::<Vec<serde_json::Value>>(&body).ok().map(|rows| {
                rows.into_iter()
                    .find(|row| row["name"] == key || row["number"].as_u64().is_some_and(|number| number.to_string() == key))
                    .unwrap_or_default()
            }),
            _ => None,
        };
        let log = match api_text(base, "GET", &format!("/runs/{key}/logs"), "") {
            (0, log) => log,
            _ => String::new(),
        };
        let fresh = log.get(printed..).unwrap_or(&log);
        let _ = stream.out.write_all(fresh.as_bytes());
        let _ = stream.out.flush();
        if !log.is_empty() {
            printed = log.len();
            mid_line = !log.ends_with('\n');
        }
        let state = row.as_ref().map(|row| row["state"].as_str().unwrap_or(""));
        match state {
            Some("succeeded") => return 0,
            Some("failed") => {
                let code = row.and_then(|row| row["exit"].as_i64()).unwrap_or(1);
                return i32::try_from(code).unwrap_or(1);
            }
            Some("pending" | "running") | None if (stream.stop)() => return 0,
            Some("pending" | "running") => std::thread::sleep(stream.pause),
            Some(_) => return 1,
            None => {
                let line = if mid_line { "\n" } else { "" };
                let _ = writeln!(stream.out, "{line}run {key} may still be going: the API stopped answering");
                return 1;
            }
        }
    }
}

pub fn main_with(args: &[String], api: Option<&str>) -> (i32, String) {
    let mut out = Vec::new();
    let code = main_stream(
        args,
        api,
        &mut Stream {
            out: &mut out,
            stop: &|| false,
            pause: std::time::Duration::ZERO,
        },
    );
    (code, String::from_utf8_lossy(&out).to_string())
}

fn main_buffered(args: &[String], api: Option<&str>) -> (i32, String) {
    if args.get(1).map(String::as_str) == Some("menu") {
        return menu_command(args, api);
    }
    if args.get(1).map(String::as_str) == Some("complete") {
        let offered = complete(&args[1..], &[], &[], &[], &[]);
        return (0, offered.join("\n"));
    }
    if args.get(1).map(String::as_str) == Some("load") {
        return load_command(args, api);
    }
    if args.get(1).map(String::as_str) == Some("files") {
        return files_command(args, api);
    }
    if args.get(1).map(String::as_str) == Some("mount") {
        return mount::mount_command(args, api);
    }
    if args.get(1).map(String::as_str) == Some("outputs") {
        return outputs_command(args, api);
    }
    if args.get(1).map(String::as_str) == Some("fetch") {
        return fetch_command(args, api);
    }
    if args.get(1).map(String::as_str) == Some("completion")
        && args.get(2).map(String::as_str) == Some("install")
    {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
        return match install_completion(std::path::Path::new(&home)) {
            Ok(()) => (0, String::new()),
            Err(err) => (1, err.to_string()),
        };
    }
    match api {
        Some(base) => main_api(args, base),
        None => main_args(args),
    }
}

pub struct SyncReport {
    pub downloaded: usize,
    pub uploaded: usize,
    /// Files that changed on both sides. Neither side was written.
    pub conflicts: Vec<String>,
}

pub fn materialize(
    dir: &std::path::Path,
    local: &std::path::Path,
    base: &str,
) -> Result<SyncReport, String> {
    std::fs::create_dir_all(dir).map_err(|err| err.to_string())?;
    std::fs::create_dir_all(local).map_err(|err| err.to_string())?;
    let client = kluge_check::CacheClient::new(base);
    let records = client.list_files("")?;
    // The digest each file had on both sides when this last ran. It says
    // which side changed since.
    let memory = local.join("synced.json");
    let mut synced: std::collections::BTreeMap<String, String> = std::fs::read_to_string(&memory)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let mut report = SyncReport { downloaded: 0, uploaded: 0, conflicts: Vec::new() };
    for file in &records {
        let dest = dir.join(&file.path);
        if !std::path::Path::new(&file.path)
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
        {
            return Err(format!("{} is not a path under the team root", file.path));
        }
        if dest.is_file() {
            let current = kluge_check::chunk_digest(&std::fs::read(&dest).map_err(|err| err.to_string())?);
            if current == file.digest {
                synced.insert(file.path.clone(), current);
                continue;
            }
            match synced.get(&file.path) {
                // Only the laptop changed. It is written back below.
                Some(last) if *last == file.digest => continue,
                // Only the cluster changed.
                Some(last) if *last == current => {}
                _ => {
                    report.conflicts.push(file.path.clone());
                    continue;
                }
            }
        }
        let cached = local.join(&file.digest);
        if !cached.is_file() {
            let bytes = client.get_chunk(&file.digest)?;
            std::fs::write(&cached, &bytes).map_err(|err| err.to_string())?;
            report.downloaded += 1;
        }
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        std::fs::copy(&cached, &dest).map_err(|err| err.to_string())?;
        #[cfg(unix)]
        if let Ok(mode) = u32::from_str_radix(&file.mode, 8) {
            use std::os::unix::fs::PermissionsExt;
            // The laptop's owner can always change the laptop's copy.
            let mode = std::fs::Permissions::from_mode(mode & 0o777 | 0o600);
            std::fs::set_permissions(&dest, mode).map_err(|err| err.to_string())?;
        }
        synced.insert(file.path.clone(), file.digest.clone());
    }
    // An object moves only by `kluge fetch`. A fetched copy is not written
    // back over one the run may have replaced.
    let objects = match kluge_check::ObjectClient::new(base).list_objects("") {
        Ok(objects) => objects,
        // A cache with no object store beside it.
        Err(err) if err.starts_with("404") => Vec::new(),
        Err(err) => return Err(err),
    };
    let mut found = Vec::new();
    walk_files(dir, &mut found)?;
    for path in found {
        let rel = path
            .strip_prefix(dir)
            .map_err(|err| err.to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        if report.conflicts.contains(&rel) || objects.iter().any(|object| object.key == rel) {
            continue;
        }
        let bytes = std::fs::read(&path).map_err(|err| err.to_string())?;
        let digest = kluge_check::chunk_digest(&bytes);
        let record = records.iter().find(|file| file.path == rel);
        if record.is_some_and(|file| file.digest == digest) {
            continue;
        }
        client.put_chunk(&digest, &bytes)?;
        let mode = record.map(|file| file.mode.clone()).unwrap_or_else(|| mode_of(&path));
        client.put_file(&rel, &digest, bytes.len() as u64, &mode)?;
        synced.insert(rel, digest);
        report.uploaded += 1;
    }
    let text = serde_json::to_string(&synced).map_err(|err| err.to_string())?;
    std::fs::write(&memory, text).map_err(|err| err.to_string())?;
    Ok(report)
}

/// `755` for a file its owner can run, and `644` for any other.
fn mode_of(path: &std::path::Path) -> String {
    #[cfg(unix)]
    if let Ok(meta) = std::fs::metadata(path) {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o100 != 0 {
            return "755".to_string();
        }
    }
    let _ = path;
    "644".to_string()
}

fn walk_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) -> Result<(), String> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in std::fs::read_dir(dir).map_err(|err| err.to_string())? {
        let entry = entry.map_err(|err| err.to_string())?;
        if entry.file_name() == ".kluge" {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            walk_files(&path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

/// The age cap `kluge load` plans with until the API reports the queue's.
const LOAD_AGE_CAP_MINUTES: u64 = 60;

fn load_command(args: &[String], api: Option<&str>) -> (i32, String) {
    let json = args.iter().any(|arg| arg == "--json");
    let page = args.iter().any(|arg| arg == "--page");
    let (snapshot, pool, runs) = if let Some(flag) = args.iter().position(|arg| arg == "--snapshot") {
        let Some(path) = args.get(flag + 1) else {
            return (1, "load needs a snapshot".to_string());
        };
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) => return (1, err.to_string()),
        };
        match serde_json::from_str::<kluge_check::LoadSnapshot>(&text) {
            Ok(snapshot) => (snapshot, serde_json::json!([]), serde_json::json!([])),
            Err(err) => return (1, err.to_string()),
        }
    } else if let Some(base) = api {
        match live_snapshot(base) {
            Ok(found) => found,
            Err(err) => return (1, err),
        }
    } else {
        return (1, "load needs a cluster".to_string());
    };
    let report = kluge_check::load_report(&snapshot);
    if json {
        let waits: Vec<_> = report
            .waits
            .iter()
            .map(|wait| {
                // The label the snapshot gave it, taken apart again.
                let (name, number) = wait.name.split_once(" #").unwrap_or((&wait.name, "0"));
                serde_json::json!({
                    "name": name,
                    "number": number.parse::<u64>().unwrap_or(0),
                    "startHours": wait.start_hours,
                    "completionHours": wait.completion_hours,
                })
            })
            .collect();
        let value = serde_json::json!({
            "pool": pool,
            "cluster": { "busy": report.busy, "free": report.free, "held": report.held },
            "mine": { "running": report.mine_running, "waitingGpuHours": report.mine_waiting_gpu_hours },
            "waits": waits,
            "runs": runs,
        });
        return (0, value.to_string());
    }
    if page {
        return (0, kluge_check::load_page(&report));
    }
    (0, kluge_check::format_load(&report))
}

/// The snapshot `kluge load` plans from, read from `GET /runs` and
/// `GET /pool`, with the two bodies as they came. Every run is the
/// caller's until the API knows its caller.
fn live_snapshot(base: &str) -> Result<(kluge_check::LoadSnapshot, serde_json::Value, serde_json::Value), String> {
    let read = |path: &str| -> Result<serde_json::Value, String> {
        match api_call(base, "GET", path, "")? {
            (200, body) => serde_json::from_str(&body).map_err(|err| err.to_string()),
            (status, body) => Err(format!("{status} {body}")),
        }
    };
    let runs = read("/runs")?;
    let pool = read("/pool")?;
    let number = |row: &serde_json::Value, key: &str| row.get(key).and_then(|item| item.as_u64()).unwrap_or(0);
    let pool_gpus = pool
        .as_array()
        .into_iter()
        .flatten()
        .map(|machine| number(machine, "gpus") * number(machine, "count"))
        .sum::<u64>() as u32;
    let caller = "me".to_string();
    let jobs = runs
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let running = match row.get("state").and_then(|item| item.as_str()) {
                Some("running") => true,
                Some("pending") => false,
                _ => return None,
            };
            let across = number(row, "across").max(1);
            let age = number(row, "age");
            Some(kluge_check::LoadJob {
                name: row_label(row),
                // An API with no accounts says nothing about whose it is.
                owner: if row["mine"] == false { String::new() } else { caller.clone() },
                on: (number(row, "gpus") / across) as u32,
                across: across as u32,
                for_hours: number(row, "for") as f64 / 3600.0,
                elapsed_hours: if running { age as f64 / 3600.0 } else { 0.0 },
                running,
                waited_minutes: if running { 0 } else { age / 60 },
            })
        })
        .collect();
    Ok((
        kluge_check::LoadSnapshot {
            pool_gpus,
            caller,
            age_cap_minutes: LOAD_AGE_CAP_MINUTES,
            jobs,
        },
        pool,
        runs,
    ))
}

/// A run the caller may not read has no name.
fn shown_name(name: &str) -> &str {
    if name.is_empty() { "-" } else { name }
}

/// A row of `GET /runs` as a person calls it: `train #42`.
fn row_label(row: &serde_json::Value) -> String {
    kluge_check::run_label(shown_name(row["name"].as_str().unwrap_or("")), row["number"].as_u64().unwrap_or(0))
}

fn files_command(args: &[String], api: Option<&str>) -> (i32, String) {
    let Some(base) = api else {
        return (1, "files needs a cluster".to_string());
    };
    let Some(dir) = args.get(2) else {
        return (1, "files needs a directory".to_string());
    };
    let dir = std::path::Path::new(dir);
    match materialize(dir, &dir.join(".kluge").join("chunks"), base) {
        Ok(report) if report.conflicts.is_empty() => (0, dir.display().to_string()),
        Ok(report) => {
            let mut lines: Vec<String> = report
                .conflicts
                .iter()
                .map(|path| format!("{path} changed here and on the cluster. Neither copy was written."))
                .collect();
            lines.push(dir.display().to_string());
            (1, lines.join("\n"))
        }
        Err(err) => (1, err),
    }
}

fn outputs_command(args: &[String], api: Option<&str>) -> (i32, String) {
    let Some(base) = api else {
        return (1, "outputs needs a cluster".to_string());
    };
    let Some(name) = args.get(2) else {
        return (1, "outputs needs a run".to_string());
    };
    match api_text(base, "GET", &format!("/runs/{name}/outputs"), "") {
        (0, body) => {
            let entries: Vec<serde_json::Value> = serde_json::from_str(&body).unwrap_or_default();
            let lines: Vec<String> = entries
                .iter()
                .map(|entry| {
                    format!(
                        "{} {} {}",
                        entry["path"].as_str().unwrap_or(""),
                        entry["size"].as_u64().unwrap_or(0),
                        entry["digest"].as_str().unwrap_or("")
                    )
                })
                .collect();
            (0, lines.join("\n"))
        }
        other => other,
    }
}

fn fetch_command(args: &[String], api: Option<&str>) -> (i32, String) {
    let Some(base) = api else {
        return (1, "fetch needs a cluster".to_string());
    };
    let Some(_name) = args.get(2) else {
        return (1, "fetch needs a run".to_string());
    };
    let Some(path) = args.get(3) else {
        return (1, "fetch needs a path".to_string());
    };
    let dest = std::path::Path::new(path);
    if let Some(parent) = dest.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        if let Err(err) = std::fs::create_dir_all(parent) {
            return (1, err.to_string());
        }
    }
    // Beside the file until it is whole, so a fetch that stops leaves no
    // half of a checkpoint under its name.
    let part = std::path::PathBuf::from(format!("{path}.part"));
    let copied = std::fs::File::create(&part)
        .map_err(|err| err.to_string())
        .and_then(|mut file| kluge_check::ObjectClient::new(base).copy_object(path, &mut file))
        .and_then(|_| std::fs::rename(&part, dest).map_err(|err| err.to_string()));
    match copied {
        Ok(()) => (0, path.clone()),
        Err(err) => {
            let _ = std::fs::remove_file(&part);
            (1, err)
        }
    }
}

fn menu_command(args: &[String], api: Option<&str>) -> (i32, String) {
    let screen = args.iter().position(|arg| arg == "--screen");
    let Some(index) = screen else {
        let screen = api.and_then(live_screen).unwrap_or(Screen {
            rows: Vec::new(),
            explain: String::new(),
            outputs: Vec::new(),
        });
        return (0, Menu::from_screen(screen).render());
    };
    let Some(path) = args.get(index + 1) else {
        return (1, "menu needs a screen file".to_string());
    };
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) => return (1, err.to_string()),
    };
    match menu_from_json(&text) {
        Ok(menu) => (0, menu.render()),
        Err(err) => (1, err),
    }
}

/// The screen of the live API: a status row for each run of `GET /runs`.
/// The explain line is the one run's, when there is one run. An API that
/// does not answer is no screen, which the menu shows as `kluge 0`.
fn live_screen(base: &str) -> Option<Screen> {
    let (200, body) = api_call(base, "GET", "/runs", "").ok()? else {
        return None;
    };
    let rows: Vec<serde_json::Value> = serde_json::from_str(&body).ok()?;
    let text = |row: &serde_json::Value, key: &str| row.get(key).and_then(|item| item.as_str()).unwrap_or("").to_string();
    let number = |row: &serde_json::Value, key: &str| row.get(key).and_then(|item| item.as_u64()).unwrap_or(0);
    Some(Screen {
        rows: rows
            .iter()
            .map(|row| format!("{} {} {} {}", row_label(row), text(row, "state"), number(row, "gpus"), number(row, "age")))
            .collect(),
        explain: if rows.len() == 1 { text(&rows[0], "explain") } else { String::new() },
        outputs: Vec::new(),
    })
}

fn main_api(args: &[String], base: &str) -> (i32, String) {
    let verb = args.get(1).map(String::as_str).unwrap_or("");
    match match_verb(verb) {
        Match::One("status") => match api_text(base, "GET", "/runs", "") {
            (0, body) => status_from_body(&body, args.get(2).map(String::as_str)),
            other => other,
        },
        Match::One("logs") => {
            let Some(name) = args.get(2) else {
                return (1, "logs needs a run".to_string());
            };
            api_text(base, "GET", &format!("/runs/{name}/logs"), "")
        }
        Match::One("cancel") => {
            let Some(name) = args.get(2) else {
                return (1, "cancel needs a run".to_string());
            };
            api_text(base, "DELETE", &format!("/runs/{name}"), "")
        }
        Match::One("explain") => {
            let Some(name) = args.get(2) else {
                return (1, "explain needs a run".to_string());
            };
            match api_text(base, "GET", &format!("/runs/{name}/explain"), "") {
                (0, body) => match serde_json::from_str::<kluge_check::Diagnostic>(&body) {
                    Ok(diagnostic) => {
                        let code = if diagnostic.severity == kluge_check::Severity::Error {
                            1
                        } else {
                            0
                        };
                        (code, kluge_check::render(&diagnostic))
                    }
                    Err(_) => (0, body),
                },
                other => other,
            }
        }
        Match::One("debug") => match debug_sentence(args) {
            Ok((sentence, _)) => (0, sentence),
            Err(err) => (1, err),
        },
        Match::One("attach") => {
            let Some(name) = args.get(2) else {
                return (1, "attach needs a run".to_string());
            };
            api_text(base, "GET", &format!("/runs/{name}/attach"), "")
        }
        _ => main_args(args),
    }
}

fn api_text(base: &str, method: &str, path: &str, body: &str) -> (i32, String) {
    match api_call(base, method, path, body) {
        Ok((200, response)) => (0, response),
        Ok((status, response)) => (1, format!("{status} {response}")),
        Err(err) => (1, err),
    }
}

fn api_call(base: &str, method: &str, path: &str, body: &str) -> Result<(u16, String), String> {
    use std::io::{Read, Write};
    let (host, auth) = kluge_check::endpoint(base);
    let mut stream = std::net::TcpStream::connect(host).map_err(|err| err.to_string())?;
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\n{auth}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|err| err.to_string())?;
    let mut buf = String::new();
    stream
        .read_to_string(&mut buf)
        .map_err(|err| err.to_string())?;
    let (head, response) = buf.split_once("\r\n\r\n").unwrap_or(("", &buf));
    let status = head
        .split_whitespace()
        .nth(1)
        .unwrap_or("0")
        .parse()
        .unwrap_or(0);
    Ok((status, response.to_string()))
}

pub fn main_args(args: &[String]) -> (i32, String) {
    let verb = args.get(1).map(String::as_str).unwrap_or("");
    match match_verb(verb) {
        Match::None => (1, unmatched_verb(verb)),
        Match::Ambiguous(names) => (1, names.join(", ")),
        Match::One("run") => {
            let local = local_diagnostics(args);
            if local
                .iter()
                .any(|item| item.severity == kluge_check::Severity::Error)
            {
                return (1, local.iter().map(kluge_check::render).collect());
            }
            match parse_invocation(args) {
                Ok(spec) => (0, kluge_check::render_sentence(&spec)),
                Err(err) => (1, err),
            }
        }
        Match::One(other) => (1, format!("{other} needs a cluster")),
    }
}

pub fn execute(args: &[String], client: &dyn CheckClient) -> (i32, String) {
    if let Some((code, out)) = dispatch_read(args, client) {
        return (code, out);
    }
    let (code, out, _) = run_with(args, Some(client));
    (code, out)
}

/// `run`, with its flags. With no client there is no cluster: the sentence is
/// checked here and nothing is submitted. Answers the exit code, the text,
/// and the submitted run.
fn run_with(args: &[String], client: Option<&dyn CheckClient>) -> (i32, String, Option<Submitted>) {
    let Flags {
        dry_run,
        json,
        strict,
        fix,
        positional,
    } = read_flags(args);
    let report = |spec: Option<&Spec>, diagnostics: &[kluge_check::Diagnostic], run: Option<&Submitted>| {
        if !json {
            return diagnostics.iter().map(kluge_check::render).collect::<String>();
        }
        let mut value = serde_json::json!({ "spec": spec, "diagnostics": diagnostics });
        if let Some(run) = run {
            value["name"] = serde_json::json!(run.name);
            value["number"] = serde_json::json!(run.number);
        }
        format!("{value}\n")
    };
    let is_error = |item: &kluge_check::Diagnostic| item.severity == kluge_check::Severity::Error;
    if fix {
        if let Some(path) = positional
            .iter()
            .find(|arg| arg.ends_with(".kluge") || arg.ends_with(".sbatch"))
        {
            let pool = client.map(|client| client.pool()).unwrap_or_default();
            let outcome = kluge_check::apply_auto(std::path::Path::new(path), &pool);
            let code = i32::from(outcome.diagnostics.iter().any(is_error));
            return (code, report(None, &outcome.diagnostics, None), None);
        }
    }
    let local = local_diagnostics(&positional);
    if local.iter().any(is_error) {
        return (1, report(None, &local, None), None);
    }
    let mut spec = match parse_invocation(&positional) {
        Ok(spec) => spec,
        Err(err) => return (1, err, None),
    };
    let owned: Vec<(String, String)> = std::env::vars().collect();
    let pairs: Vec<(&str, &str)> = owned.iter().map(|(key, value)| (key.as_str(), value.as_str())).collect();
    kluge_check::fill_export(&mut spec, &pairs);
    let found = match client {
        Some(client) => match client.check(&spec) {
            Ok(diagnostics) => diagnostics,
            Err(err) => return (1, err, None),
        },
        None => local,
    };
    let failed = found.iter().any(is_error)
        || (strict
            && found
                .iter()
                .any(|item| item.severity == kluge_check::Severity::Warning));
    if failed {
        return (1, report(Some(&spec), &found, None), None);
    }
    let run = match client {
        Some(client) if !dry_run => match client.submit(&spec) {
            Ok(run) => Some(run),
            Err(err) => return (1, err, None),
        },
        _ => None,
    };
    let mut out = report(Some(&spec), &found, run.as_ref());
    if !json {
        out.push_str(&kluge_check::render_sentence(&spec));
        if let Some(run) = &run {
            out.push_str(&run.lines());
        }
    }
    (0, out, run)
}

fn dispatch_read(args: &[String], client: &dyn CheckClient) -> Option<(i32, String)> {
    let verb = args.get(1).map(String::as_str).unwrap_or("");
    match match_verb(verb) {
        Match::One("status") => Some(show_status(args.get(2).map(String::as_str), client)),
        Match::One("logs") => Some(show_logs(args.get(2).map(String::as_str), client)),
        Match::One("cancel") => Some(cancel_run(args.get(2).map(String::as_str), client)),
        Match::One("explain") => Some(explain_run(args.get(2).map(String::as_str), client)),
        Match::One("debug") => Some(debug_run(args, client)),
        Match::One("attach") => Some(attach_run(args.get(2).map(String::as_str), client)),
        _ => None,
    }
}

#[derive(Clone)]
struct StatusRow {
    number: u64,
    name: String,
    state: String,
    gpus: u64,
    age: u64,
    explain: String,
}

fn show_status(name: Option<&str>, client: &dyn CheckClient) -> (i32, String) {
    let rows = client
        .list()
        .unwrap_or_default()
        .into_iter()
        .map(|item| StatusRow {
            number: 0,
            name: item,
            state: "pending".to_string(),
            gpus: 0,
            age: 0,
            explain: String::new(),
        })
        .collect::<Vec<_>>();
    render_status(&rows, name, Some(client))
}

fn status_from_body(body: &str, name: Option<&str>) -> (i32, String) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return (0, body.to_string());
    };
    let rows = value
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| StatusRow {
                    number: item["number"].as_u64().unwrap_or(0),
                    name: item["name"].as_str().unwrap_or("").to_string(),
                    state: item["state"].as_str().unwrap_or("pending").to_string(),
                    gpus: item["gpus"].as_u64().unwrap_or(0),
                    age: item["age"].as_u64().unwrap_or(0),
                    explain: item["explain"].as_str().unwrap_or("").to_string(),
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    render_status(&rows, name, None)
}

fn render_status(
    rows: &[StatusRow],
    name: Option<&str>,
    client: Option<&dyn CheckClient>,
) -> (i32, String) {
    let Some(name) = name else {
        return (0, status_table(rows));
    };
    let of = |wanted: &dyn Fn(&StatusRow) -> bool| rows.iter().filter(|row| wanted(row)).cloned().collect::<Vec<_>>();
    let mut hits = of(&|row| row.number > 0 && row.number.to_string() == name);
    if hits.is_empty() {
        hits = of(&|row| row.name == name);
    }
    if hits.is_empty() {
        hits = of(&|row| row.name.starts_with(name));
    }
    match hits.len() {
        1 => {
            let mut row = hits[0].clone();
            if row.explain.is_empty() {
                if let Some(client) = client {
                    if let Ok(diagnostic) = client.explain(&row.name) {
                        row.explain = diagnostic.message;
                    }
                }
            }
            let mut out = status_table(std::slice::from_ref(&row));
            if !row.explain.is_empty() {
                out.push('\n');
                out.push_str(&row.explain);
            }
            (0, out)
        }
        0 => (1, format!("unknown run {name}")),
        _ if hits.iter().all(|row| row.name == hits[0].name) => (0, status_table(&hits)),
        _ => (
            1,
            format!(
                "parse.ambiguous {}",
                hits.iter()
                    .map(|row| row.name.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
        ),
    }
}

fn status_table(rows: &[StatusRow]) -> String {
    let numbered = rows.iter().any(|row| row.number > 0);
    let mut lines = vec![format!("{}NAME STATE GPUS AGE", if numbered { "RUN " } else { "" })];
    for row in rows {
        let number = match (numbered, row.number) {
            (false, _) => String::new(),
            (true, 0) => "- ".to_string(),
            (true, number) => format!("{number} "),
        };
        lines.push(format!("{number}{} {} {} {}", shown_name(&row.name), row.state, row.gpus, row.age));
    }
    lines.join("\n")
}

fn show_logs(name: Option<&str>, client: &dyn CheckClient) -> (i32, String) {
    let Some(name) = name else {
        return (1, "logs needs a run".to_string());
    };
    match client.logs(name) {
        Ok(body) => (0, body),
        Err(err) => (1, err),
    }
}

fn cancel_run(name: Option<&str>, client: &dyn CheckClient) -> (i32, String) {
    let Some(name) = name else {
        return (1, "cancel needs a run".to_string());
    };
    match client.cancel(name) {
        Ok(()) => (0, name.to_string()),
        Err(err) => (1, err),
    }
}

fn debug_sentence(args: &[String]) -> Result<(String, Spec), String> {
    let mut positional = vec![args[0].clone(), "run".to_string()];
    positional.extend(args.iter().skip(2).cloned());
    let spec = parse_invocation(&positional)?;
    let kind = spec
        .on
        .as_ref()
        .map(|shape| shape.kind.clone())
        .unwrap_or_else(|| "h100".to_string());
    let mut rewritten = spec;
    rewritten.on = Some(kluge_check::GpuShape { count: 1, kind });
    rewritten.across = 1;
    let sentence = kluge_check::render_sentence(&rewritten);
    Ok((sentence, rewritten))
}

fn debug_run(args: &[String], client: &dyn CheckClient) -> (i32, String) {
    let (sentence, rewritten) = match debug_sentence(args) {
        Ok(pair) => pair,
        Err(err) => return (1, err),
    };
    match client.submit(&rewritten) {
        Ok(_) => (0, sentence),
        Err(err) => (1, err),
    }
}

fn attach_run(name: Option<&str>, client: &dyn CheckClient) -> (i32, String) {
    let Some(name) = name else {
        return (1, "attach needs a run".to_string());
    };
    match client.attach(name) {
        Ok(target) => (0, target),
        Err(err) => (1, err),
    }
}

fn explain_run(name: Option<&str>, client: &dyn CheckClient) -> (i32, String) {
    let Some(name) = name else {
        return (1, "explain needs a run".to_string());
    };
    match client.explain(name) {
        Ok(diagnostic) => {
            let code = if diagnostic.severity == kluge_check::Severity::Error {
                1
            } else {
                0
            };
            (code, kluge_check::render(&diagnostic))
        }
        Err(err) => (1, err),
    }
}

fn local_diagnostics(args: &[String]) -> Vec<kluge_check::Diagnostic> {
    if !matches!(args.get(1).map(String::as_str).map(match_verb), Some(Match::One("run"))) {
        return Vec::new();
    }
    let rest = &args[2..];
    let Some(head) = rest.first() else {
        return kluge_check::check_local_layers("", "", "");
    };
    let base = klugefile_text();
    if head.ends_with(".sbatch") {
        let text = std::fs::read_to_string(head).unwrap_or_default();
        let mut found = kluge_check::check_local_sbatch(&text);
        // The other layers may say how long.
        if parse_run(rest).is_ok_and(|spec| spec.duration.is_some()) {
            found.retain(|item| !(item.code == kluge_check::Code::ParseDuration && item.message == "for is missing"));
        }
        return found;
    }
    if head.ends_with(".kluge") {
        let text = std::fs::read_to_string(head).unwrap_or_default();
        return kluge_check::check_local_layers(&base, &text, "");
    }
    if has_bare_argument(rest) {
        let mut found = kluge_check::refusal_of(kluge_check::Code::ParseUnknown, "unknown phrase", &rest[1]);
        found.notes.push(format!("{QUOTE_IT}: {}", quote_the_command(rest)));
        return vec![found];
    }
    let mut text = format!("run {head}\n");
    let mut index = 1;
    while index < rest.len() {
        text.push_str(&rest[index]);
        text.push(' ');
        index += 1;
        while index < rest.len() && !is_phrase(&rest[index]) {
            text.push_str(&rest[index]);
            text.push(' ');
            index += 1;
        }
        text.push('\n');
    }
    kluge_check::check_local_layers(&base, &text, "")
}

pub fn submit_body(args: &[String], env: &[(&str, &str)]) -> Result<String, String> {
    let spec = submit_spec(args, env)?;
    serde_json::to_string(&spec).map_err(|err| err.to_string())
}

pub fn submit_spec(args: &[String], env: &[(&str, &str)]) -> Result<Spec, String> {
    let mut spec = parse_invocation(args)?;
    kluge_check::fill_export(&mut spec, env);
    Ok(spec)
}

pub fn parse_invocation(args: &[String]) -> Result<Spec, String> {
    let verb = args.get(1).map(String::as_str).unwrap_or("");
    match match_verb(verb) {
        Match::One("run") => parse_run(&args[2..]),
        Match::One(_) => Err(format!("verb {verb} is not run")),
        Match::Ambiguous(names) => Err(names.join(", ")),
        Match::None => Err(unmatched_verb(verb)),
    }
}

fn unmatched_verb(token: &str) -> String {
    let mut names = Vec::new();
    if token.len() >= 2 {
        let prefix = &token[..2];
        names.extend(kluge_check::VERBS.iter().copied().filter(|name| name.starts_with(prefix)));
    }
    for synonym in ["stop", "ssh"] {
        if synonym.starts_with(token) {
            let canonical = if synonym == "stop" { "cancel" } else { "attach" };
            if !names.contains(&canonical) {
                names.push(canonical);
            }
        }
    }
    if names.is_empty() {
        format!("unknown verb {token}")
    } else {
        names.join(", ")
    }
}

/// The text of the `Klugefile` in the current directory, or the nearest
/// one above it. Empty when there is none.
fn klugefile_text() -> String {
    let Ok(start) = std::env::current_dir() else {
        return String::new();
    };
    start
        .ancestors()
        .find_map(|dir| std::fs::read_to_string(dir.join("Klugefile")).ok())
        .unwrap_or_default()
}

fn parse_run(args: &[String]) -> Result<Spec, String> {
    let head = args.first().ok_or_else(|| "run is missing".to_string())?;
    let base = lex(&klugefile_text()).map_err(|err| format!("Klugefile: {err:?}"))?;
    if head.ends_with(".sbatch") {
        let text = std::fs::read_to_string(head).map_err(|err| err.to_string())?;
        let read = read_sbatch(&text).map_err(|err| format!("{}: {}", err.line, err.text))?;
        let cli = phrase_lines(&args[1..])?;
        let mut spec = kluge_check::resolve_over(&base, read, &cli).map_err(|err| format!("{err:?}"))?;
        if spec.dir.is_none() {
            if let Some(parent) = std::path::Path::new(head).parent() {
                if !parent.as_os_str().is_empty() {
                    spec.dir = Some(parent.to_string_lossy().to_string());
                }
            }
        }
        return Ok(spec);
    }
    if head.ends_with(".kluge") {
        let text = std::fs::read_to_string(head).map_err(|err| err.to_string())?;
        let file = lex(&text).map_err(|err| format!("{err:?}"))?;
        let cli = phrase_lines(&args[1..])?;
        return resolve(&base, &file, &cli).map_err(|err| format!("{err:?}"));
    }
    if has_bare_argument(args) {
        return Err(format!(
            "`{}` after `{}` is not a phrase. {QUOTE_IT}:\n  {}",
            args[1],
            args[0],
            quote_the_command(args)
        ));
    }
    let mut lines = vec![format!("run {head}")];
    lines.extend(phrase_lines(&args[1..])?.into_iter().map(|phrase| format!("{} {}", phrase.name, phrase.value)));
    let phrases = lex(&lines.join("\n")).map_err(|err| format!("{err:?}"))?;
    resolve(&base, &[], &phrases).map_err(|err| format!("{err:?}"))
}

const QUOTE_IT: &str = "A command with arguments is one quoted word";

/// Whether the word after a typed command is one of its arguments.
fn has_bare_argument(args: &[String]) -> bool {
    args.get(1).is_some_and(|next| {
        let abbreviation = next.starts_with('-')
            && matches!(match_phrase(next), Match::One(name) if name != next.trim_start_matches('-'));
        abbreviation || !is_phrase(next)
    })
}

/// What to type instead, when the word after a typed command is one of its
/// arguments. The command is taken to end at the first undashed phrase.
fn quote_the_command(args: &[String]) -> String {
    let end = args
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, word)| !word.starts_with('-') && is_phrase(word))
        .map_or(args.len(), |(index, _)| index);
    let command = kluge_check::join_words(&args[..end]).replace('\'', r"'\''");
    let rest: String = args[end..].iter().map(|word| format!(" {word}")).collect();
    format!("kluge run '{command}'{rest}")
}

fn phrase_lines(args: &[String]) -> Result<Vec<Phrase>, String> {
    let mut text = String::new();
    let mut index = 0;
    while index < args.len() {
        let token = &args[index];
        let name = match match_phrase(token) {
            Match::One(name) => name,
            Match::None => return Err(format!("unknown phrase {token}")),
            Match::Ambiguous(names) => return Err(names.join(", ")),
        };
        index += 1;
        let mut value = Vec::new();
        while index < args.len() && !is_phrase(&args[index]) {
            value.push(args[index].as_str());
            index += 1;
        }
        text.push_str(name);
        text.push(' ');
        text.push_str(&value.join(" "));
        text.push('\n');
    }
    lex(&text).map_err(|err| format!("{err:?}"))
}

fn is_phrase(token: &str) -> bool {
    matches!(match_phrase(token), Match::One(_))
}
