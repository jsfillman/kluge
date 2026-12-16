//! The team root, offered over the storage protocol. There is one copy of
//! the tree, and it is the one the runs mount.
//! See docs/spec/storage.md "The team root as the store".
use crate::person::{as_controller, as_person};
use kluge_check::{decode_path, FileMeta, ObjectMeta, Person};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::SystemTime;

const OWN: &str = ".kluge-cache";

pub struct TeamStore {
    root: PathBuf,
    spill: u64,
    /// The digest of each file as last read, with the size and time it had.
    memo: Mutex<HashMap<PathBuf, (u64, SystemTime, String)>>,
    /// One writer at a time for the list of put files and for part chunks.
    writing: Mutex<()>,
    next: AtomicU64,
}

pub enum Body {
    Bytes(Vec<u8>),
    File(File, u64),
}

pub struct Reply {
    pub status: u16,
    pub headers: Vec<String>,
    pub body: Body,
}

impl Reply {
    pub(crate) fn new(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Reply { status, headers: Vec::new(), body: Body::Bytes(body.into()) }
    }
}

/// A refusal: the status and what to say.
type Refused = (u16, String);

fn bad(why: impl ToString) -> Refused {
    (400, why.to_string())
}

fn absent() -> Refused {
    (404, "not offered".to_string())
}

#[derive(Default)]
struct Trees {
    dirs: Vec<PathBuf>,
    intos: Vec<PathBuf>,
}

struct Found {
    path: PathBuf,
    rel: String,
    size: u64,
    modified: SystemTime,
    mode: u32,
    object: bool,
}

impl TeamStore {
    pub fn open(root: &Path, spill: u64) -> Self {
        TeamStore {
            root: root.canonicalize().unwrap_or_else(|_| root.to_path_buf()),
            spill,
            memo: Mutex::new(HashMap::new()),
            writing: Mutex::new(()),
            next: AtomicU64::new(0),
        }
    }

    /// Whether a request path is this store's to answer.
    pub fn routes(path: &str) -> bool {
        let path = path.split('?').next().unwrap_or(path);
        path == "/files"
            || path == "/objects"
            || ["/files/", "/objects/", "/chunks/"].iter().any(|start| path.starts_with(start))
            || (path.starts_with("/runs/") && path.ends_with("/outputs"))
    }

    /// Offer an accepted run's `dir` and `into`.
    pub fn remember(&self, name: &str, dir: Option<&str>, into: Option<&str>) {
        if !plain_name(name) {
            return;
        }
        let runs = self.root.join(OWN).join("runs");
        let record = serde_json::json!({ "dir": dir, "into": into }).to_string();
        let _ = std::fs::create_dir_all(&runs);
        let _ = std::fs::write(runs.join(name), record);
    }

    /// Answer as this person, so that the filesystem says what they may
    /// have. None is the controller itself.
    pub fn handle(&self, method: &str, target: &str, range: Option<&str>, body: &mut dyn Read, who: Option<&Person>) -> Reply {
        as_person(who, || self.answer(method, target, range, body))
            .unwrap_or_else(|why| Err((500, why)))
            .unwrap_or_else(|(status, why)| Reply::new(status, why))
    }

    fn answer(&self, method: &str, target: &str, range: Option<&str>, body: &mut dyn Read) -> Result<Reply, Refused> {
        let (route, query) = target.split_once('?').unwrap_or((target, ""));
        let prefix = query.split('&').find_map(|part| part.strip_prefix("prefix=")).unwrap_or("");
        let prefix = decode_path(prefix).ok_or_else(|| bad("prefix"))?;
        if let Some(name) = route.strip_prefix("/runs/").and_then(|rest| rest.strip_suffix("/outputs")) {
            return self.outputs(name);
        }
        if let Some(digest) = route.strip_prefix("/chunks/") {
            return match method {
                "PUT" => self.put_chunk(digest, range, body),
                "GET" => self.get_chunk(digest),
                _ => Err(absent()),
            };
        }
        if let Some(path) = route.strip_prefix("/files/") {
            if method != "PUT" {
                return Err(absent());
            }
            return self.put_file(&decode_path(path).ok_or_else(|| bad("path"))?, body);
        }
        if let Some(key) = route.strip_prefix("/objects/") {
            let key = decode_path(key).ok_or_else(|| bad("path"))?;
            return match method {
                "PUT" => self.put_object(&key, body),
                "GET" => {
                    let found = self.offered(&key)?;
                    let file = File::open(&found.path).map_err(bad)?;
                    Ok(Reply { status: 200, headers: Vec::new(), body: Body::File(file, found.size) })
                }
                "HEAD" => {
                    let found = self.offered(&key)?;
                    let digest = self.digest(&found).map_err(bad)?;
                    let headers = vec![format!("X-Kluge-Size: {}", found.size), format!("X-Kluge-Digest: {digest}")];
                    Ok(Reply { headers, ..Reply::new(200, "") })
                }
                _ => Err(absent()),
            };
        }
        if method != "GET" {
            return Err(absent());
        }
        let found = self.walk().into_iter().filter(|file| file.rel.starts_with(&prefix));
        let json = if route == "/files" {
            let files: Vec<FileMeta> = found
                .filter(|file| !file.object)
                .filter_map(|file| {
                    // A file that cannot be read, or is gone, is not offered.
                    let digest = self.digest(&file).ok()?;
                    Some(FileMeta { path: file.rel, digest, size: file.size, mode: format!("{:o}", file.mode) })
                })
                .collect();
            serde_json::to_vec(&files)
        } else {
            let objects: Vec<ObjectMeta> = found.filter(|file| file.object).map(|file| self.object(file)).collect();
            serde_json::to_vec(&objects)
        };
        Ok(Reply::new(200, json.map_err(bad)?))
    }

    fn outputs(&self, name: &str) -> Result<Reply, Refused> {
        if !plain_name(name) {
            return Err(absent());
        }
        let trees = self.run(name).ok_or_else(absent)?;
        let rows: Vec<_> = self
            .walk()
            .into_iter()
            .filter(|file| trees.intos.iter().any(|into| file.path.starts_with(into)))
            .map(|file| self.object(file))
            .map(|item| serde_json::json!({ "path": item.key, "size": item.size, "digest": item.digest }))
            .collect();
        Ok(Reply::new(200, serde_json::to_vec(&rows).map_err(bad)?))
    }

    /// An object's listing. One over the spill size is not read for it.
    fn object(&self, file: Found) -> ObjectMeta {
        let digest = if file.size > self.spill { String::new() } else { self.digest(&file).unwrap_or_default() };
        ObjectMeta { key: file.rel, size: file.size, digest }
    }

    fn run(&self, name: &str) -> Option<Trees> {
        let text = as_controller(|| std::fs::read_to_string(self.root.join(OWN).join("runs").join(name))).ok()?;
        let value: serde_json::Value = serde_json::from_str(&text).ok()?;
        let tree = |key: &str| -> Vec<PathBuf> {
            let Some(path) = value[key].as_str() else { return Vec::new() };
            // Through links, as the directory check reads it.
            let path = self.root.join(path);
            let path = path.canonicalize().unwrap_or(path);
            if path.starts_with(&self.root) { vec![path] } else { Vec::new() }
        };
        Some(Trees { dirs: tree("dir"), intos: tree("into") })
    }

    fn trees(&self) -> Trees {
        let mut all = Trees::default();
        let names: Vec<_> = as_controller(|| {
            let entries = std::fs::read_dir(self.root.join(OWN).join("runs"));
            entries.into_iter().flatten().flatten().map(|entry| entry.file_name()).collect()
        });
        for name in names {
            if let Some(trees) = name.to_str().and_then(|name| self.run(name)) {
                all.dirs.extend(trees.dirs);
                all.intos.extend(trees.intos);
            }
        }
        all
    }

    fn puts(&self) -> BTreeSet<String> {
        let text = as_controller(|| std::fs::read_to_string(self.root.join(OWN).join("puts"))).unwrap_or_default();
        text.lines().map(str::to_string).collect()
    }

    /// Every offered file, by path.
    fn walk(&self) -> Vec<Found> {
        let trees = self.trees();
        let mut found = BTreeMap::new();
        let mut waiting: Vec<PathBuf> = trees.dirs.iter().chain(&trees.intos).cloned().collect();
        let mut seen = BTreeSet::new();
        while let Some(dir) = waiting.pop() {
            if !seen.insert(dir.clone()) {
                continue;
            }
            for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                if entry.file_name().to_string_lossy().starts_with(".kluge") {
                    continue;
                }
                // `file_type` does not follow a link, so a link is neither.
                match entry.file_type() {
                    Ok(kind) if kind.is_dir() => waiting.push(entry.path()),
                    Ok(kind) if kind.is_file() => self.add(entry.path(), &trees, &mut found),
                    _ => {}
                }
            }
        }
        for rel in self.puts() {
            if let Ok(path) = self.place(&rel) {
                self.add(path, &trees, &mut found);
            }
        }
        found.into_values().collect()
    }

    fn add(&self, path: PathBuf, trees: &Trees, found: &mut BTreeMap<String, Found>) {
        use std::os::unix::fs::PermissionsExt;
        let Ok(meta) = std::fs::symlink_metadata(&path) else { return };
        let Some(rel) = path.strip_prefix(&self.root).ok().and_then(|rel| rel.to_str()).map(str::to_string) else {
            return;
        };
        // One the caller cannot open is not theirs to know of.
        if !meta.is_file() || File::open(&path).is_err() {
            return;
        }
        let object = meta.len() > self.spill || trees.intos.iter().any(|into| path.starts_with(into));
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        let mode = meta.permissions().mode() & 0o777;
        found.insert(rel.clone(), Found { path, rel, size: meta.len(), modified, mode, object });
    }

    fn offered(&self, rel: &str) -> Result<Found, Refused> {
        self.place(rel)?;
        self.walk().into_iter().find(|file| file.rel == rel).ok_or_else(absent)
    }

    fn digest(&self, file: &Found) -> std::io::Result<String> {
        if let Some((size, modified, digest)) = self.memo.lock().expect("memo").get(&file.path) {
            if (*size, *modified) == (file.size, file.modified) {
                return Ok(digest.clone());
            }
        }
        let digest = hash(&mut File::open(&file.path)?)?;
        self.memo
            .lock()
            .expect("memo")
            .insert(file.path.clone(), (file.size, file.modified, digest.clone()));
        Ok(digest)
    }

    /// Where a path is, when it is a path this store may touch.
    fn place(&self, rel: &str) -> Result<PathBuf, Refused> {
        let path = Path::new(rel);
        let allowed = !rel.is_empty()
            && !rel.contains(['\n', '\0'])
            && path.components().all(|part| match part {
                Component::Normal(name) => !name.to_string_lossy().starts_with(".kluge"),
                _ => false,
            });
        if !allowed {
            return Err(bad(format!("{rel} is not a path under the team root")));
        }
        let full = self.root.join(path);
        if full.is_symlink() {
            return Err(bad(format!("{rel} is a link")));
        }
        // The nearest directory that exists says where this really is.
        let real = full.ancestors().skip(1).find_map(|up| up.canonicalize().ok());
        match real {
            Some(real) if real.starts_with(&self.root) => Ok(full),
            _ => Err(bad(format!("{rel} leaves the team root"))),
        }
    }

    fn chunk(&self, digest: &str) -> Result<PathBuf, Refused> {
        if digest.len() == 64 && digest.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')) {
            Ok(self.root.join(OWN).join("chunks").join(digest))
        } else {
            Err(bad("digest"))
        }
    }

    /// Chunks wait in the controller's own directory, so this is its work.
    fn put_chunk(&self, digest: &str, range: Option<&str>, body: &mut dyn Read) -> Result<Reply, Refused> {
        as_controller(|| self.keep_chunk(digest, range, body))
    }

    fn keep_chunk(&self, digest: &str, range: Option<&str>, body: &mut dyn Read) -> Result<Reply, Refused> {
        let done = self.chunk(digest)?;
        std::fs::create_dir_all(done.parent().expect("chunks")).map_err(bad)?;
        let part = match range {
            None => {
                let part = done.with_extension(format!("{}.tmp", self.next.fetch_add(1, Ordering::SeqCst)));
                copy_to(&part, body).map_err(bad)?;
                part
            }
            Some(range) => {
                let (start, end, total) = parse_range(range).ok_or_else(|| bad("range"))?;
                let _one = self.writing.lock().expect("writing");
                let part = done.with_extension("part");
                let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&part).map_err(bad)?;
                let have = file.metadata().map_err(bad)?.len();
                if end < start || end >= total || start != have {
                    return Err(bad(format!("range: {have} bytes of {total} are here")));
                }
                let wrote = std::io::copy(&mut body.take(end - start + 1), &mut file).map_err(bad)?;
                if have + wrote < total {
                    return Ok(Reply::new(200, ""));
                }
                part
            }
        };
        let same = File::open(&part).and_then(|mut file| hash(&mut file)).map_err(bad)? == digest;
        if !same {
            let _ = std::fs::remove_file(&part);
            return Err(bad("digest"));
        }
        std::fs::rename(&part, &done).map_err(bad)?;
        Ok(Reply::new(200, ""))
    }

    /// A file whose bytes are this chunk now, opened. One that waits was put
    /// by someone who had the bytes. Any other the caller has to be able to
    /// open.
    fn find_chunk(&self, digest: &str) -> Option<File> {
        let is_it = |path: &PathBuf| {
            File::open(path).and_then(|mut file| hash(&mut file)).is_ok_and(|found| found == digest)
        };
        let waiting = self.chunk(digest).ok()?;
        if let Ok(file) = as_controller(|| File::open(&waiting)) {
            return Some(file);
        }
        let known = |store: &Self| -> Vec<PathBuf> {
            let memo = store.memo.lock().expect("memo");
            memo.iter().filter(|(_, (_, _, found))| found == digest).map(|(path, _)| path.clone()).collect()
        };
        if let Some(path) = known(self).into_iter().find(is_it) {
            return File::open(path).ok();
        }
        // After a restart nothing is remembered until a list is read.
        self.walk().into_iter().filter(|file| !file.object).find_map(|file| {
            (self.digest(&file).ok()? == digest && is_it(&file.path)).then(|| File::open(&file.path).ok())?
        })
    }

    fn get_chunk(&self, digest: &str) -> Result<Reply, Refused> {
        self.chunk(digest).map_err(|_| absent())?;
        let file = self.find_chunk(digest).ok_or_else(absent)?;
        let size = file.metadata().map_err(bad)?.len();
        Ok(Reply { status: 200, headers: Vec::new(), body: Body::File(file, size) })
    }

    fn put_file(&self, rel: &str, body: &mut dyn Read) -> Result<Reply, Refused> {
        let path = self.place(rel)?;
        let record: serde_json::Value = serde_json::from_reader(body).map_err(|_| bad("file record"))?;
        let digest = record["digest"].as_str().unwrap_or("");
        let mode = u32::from_str_radix(record["mode"].as_str().unwrap_or("644"), 8).map_err(|_| bad("mode"))? & 0o777;
        let waiting = self.chunk(digest)?;
        let mut from = self.find_chunk(digest).ok_or_else(|| bad("no such chunk"))?;
        self.write(rel, &path, Some(mode), &mut from)?;
        let _ = as_controller(|| std::fs::remove_file(waiting));
        Ok(Reply::new(200, ""))
    }

    fn put_object(&self, rel: &str, body: &mut dyn Read) -> Result<Reply, Refused> {
        let path = self.place(rel)?;
        self.write(rel, &path, None, body)?;
        Ok(Reply::new(200, ""))
    }

    /// Write one file in one rename, and offer it.
    fn write(&self, rel: &str, path: &Path, mode: Option<u32>, from: &mut dyn Read) -> Result<(), Refused> {
        use std::os::unix::fs::PermissionsExt;
        let dir = path.parent().expect("a parent");
        let refused = |err: std::io::Error| {
            let status = if err.kind() == std::io::ErrorKind::PermissionDenied { 403 } else { 400 };
            (status, format!("{rel}: {err}"))
        };
        let owned = crate::person::is_acting();
        std::os::unix::fs::DirBuilderExt::mode(std::fs::DirBuilder::new().recursive(true), if owned { 0o700 } else { 0o777 })
            .create(dir)
            .map_err(refused)?;
        // Closed to others, or to all but the group where the directory is shared.
        let mode = if owned {
            let shared = std::fs::metadata(dir).is_ok_and(|meta| meta.permissions().mode() & 0o2050 == 0o2050);
            Some(mode.unwrap_or(0o644) & if shared { 0o750 } else { 0o700 })
        } else {
            mode
        };
        let part = dir.join(format!(".kluge-put-{}", self.next.fetch_add(1, Ordering::SeqCst)));
        let written = copy_to(&part, from)
            .and_then(|_| match mode {
                Some(mode) => std::fs::set_permissions(&part, std::fs::Permissions::from_mode(mode)),
                None => Ok(()),
            })
            .and_then(|_| std::fs::rename(&part, path));
        if let Err(err) = written {
            let _ = std::fs::remove_file(&part);
            return Err(refused(err));
        }
        as_controller(|| self.offer(rel))
    }

    /// Keep the name of a file that came in through the API.
    fn offer(&self, rel: &str) -> Result<(), Refused> {
        let _one = self.writing.lock().expect("writing");
        if !self.puts().contains(rel) {
            let own = self.root.join(OWN);
            std::fs::create_dir_all(&own).map_err(bad)?;
            let mut list = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(own.join("puts"))
                .map_err(bad)?;
            writeln!(list, "{rel}").map_err(bad)?;
        }
        Ok(())
    }
}

fn plain_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\0'])
}

/// Copy all of `from`. A body that ends early is an error.
fn copy_to(path: &Path, from: &mut dyn Read) -> std::io::Result<()> {
    let mut file = File::create(path)?;
    std::io::copy(from, &mut file)?;
    file.sync_all()
}

fn hash(from: &mut impl Read) -> std::io::Result<String> {
    let mut digest = Sha256::new();
    std::io::copy(from, &mut digest)?;
    Ok(digest.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

fn parse_range(value: &str) -> Option<(u64, u64, u64)> {
    let (span, total) = value.trim().strip_prefix("bytes ")?.split_once('/')?;
    let (start, end) = span.split_once('-')?;
    Some((start.parse().ok()?, end.parse().ok()?, total.parse().ok()?))
}

/// `volume.spill` as the chart writes it: `1Gi`, `512Mi`, `4Ki`, or bytes.
pub fn spill_bytes(value: &str) -> Option<u64> {
    let (number, unit) = [("Ki", 1u64 << 10), ("Mi", 1 << 20), ("Gi", 1 << 30), ("Ti", 1 << 40)]
        .iter()
        .find_map(|(suffix, unit)| value.strip_suffix(suffix).map(|number| (number, *unit)))
        .unwrap_or((value, 1));
    number.trim().parse::<u64>().ok()?.checked_mul(unit)
}

/// The request body: what was read past the head, then the rest of it.
pub struct Incoming<R: Read> {
    pub early: std::io::Cursor<Vec<u8>>,
    pub rest: R,
    pub left: u64,
}

impl<R: Read> Read for Incoming<R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let most = (out.len() as u64).min(self.left) as usize;
        if most == 0 {
            return Ok(0);
        }
        let mut n = self.early.read(&mut out[..most])?;
        if n == 0 {
            n = self.rest.read(&mut out[..most])?;
        }
        if n == 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "the body ended early"));
        }
        self.left -= n as u64;
        Ok(n)
    }
}
