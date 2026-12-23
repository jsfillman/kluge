//! `kluge mount DIR`: the cache and the object names as a read-only tree.
//! See docs/spec/desktop.md "The mount".
use kluge_check::{FileMeta, ObjectMeta};
use std::collections::{BTreeMap, BTreeSet};

/// The one thing that opening a file reads from the cluster.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fetch {
    Chunk { digest: String },
    /// The digest is empty for an object too large to hash for a list.
    Object { key: String, digest: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub dir: bool,
    pub size: u64,
    pub mode: u32,
    fetch: Option<Fetch>,
}

/// The tree as last listed. Paths start with `/`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MountTree {
    entries: BTreeMap<String, Entry>,
    children: BTreeMap<String, BTreeSet<String>>,
}

impl MountTree {
    pub fn new(files: &[FileMeta], objects: &[ObjectMeta]) -> Self {
        let mut tree = MountTree::default();
        tree.directory("");
        for file in files {
            let run = u32::from_str_radix(&file.mode, 8).unwrap_or(0) & 0o100 != 0;
            let mode = if run { 0o555 } else { 0o444 };
            tree.add(&file.path, file.size, mode, Fetch::Chunk { digest: file.digest.clone() });
        }
        for object in objects {
            let fetch = Fetch::Object { key: object.key.clone(), digest: object.digest.clone() };
            tree.add(&object.key, object.size, 0o444, fetch);
        }
        tree
    }

    fn directory(&mut self, path: &str) {
        let path = if path.is_empty() { "/" } else { path };
        self.children.entry(path.to_string()).or_default();
        self.entries
            .entry(path.to_string())
            .or_insert(Entry { dir: true, size: 0, mode: 0o555, fetch: None });
    }

    fn add(&mut self, path: &str, size: u64, mode: u32, fetch: Fetch) {
        let parts: Vec<&str> = path.split('/').collect();
        if parts.iter().any(|part| part.is_empty() || *part == "." || *part == "..") {
            return;
        }
        let mut at = String::new();
        for (index, part) in parts.iter().enumerate() {
            let parent = if at.is_empty() { "/" } else { at.as_str() };
            self.children.entry(parent.to_string()).or_default().insert(part.to_string());
            at = format!("{at}/{part}");
            if index + 1 < parts.len() {
                self.directory(&at);
            }
        }
        self.entries.insert(at, Entry { dir: false, size, mode, fetch: Some(fetch) });
    }

    /// The names in a directory. None when the path is not one.
    pub fn list(&self, path: &str) -> Option<Vec<String>> {
        Some(self.children.get(path)?.iter().cloned().collect())
    }

    pub fn entry(&self, path: &str) -> Option<&Entry> {
        self.entries.get(path)
    }

    pub fn fetch(&self, path: &str) -> Option<Fetch> {
        self.entries.get(path)?.fetch.clone()
    }
}

pub(crate) fn mount_command(args: &[String], api: Option<&str>) -> (i32, String) {
    let Some(base) = api else {
        return (1, "mount needs a cluster".to_string());
    };
    let Some(dir) = args.get(2) else {
        return (1, "mount needs a directory".to_string());
    };
    #[cfg(target_os = "macos")]
    return macos::mount(base, std::path::Path::new(dir));
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (base, dir);
        (1, "mount needs macFUSE, which is for macOS".to_string())
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::{Fetch, MountTree};
    use kluge_check::{CacheClient, ObjectClient};
    use std::collections::HashMap;
    use std::ffi::{c_char, c_int, c_void, CStr, CString};
    use std::fs::File;
    use std::os::unix::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant, SystemTime};

    /// How long a listing is used before it is read again.
    const FRESH: Duration = Duration::from_secs(2);
    const LIBRARY: &CStr = c"/usr/local/lib/libfuse.2.dylib";

    struct Listed {
        tree: MountTree,
        read: Instant,
        /// When each file was first seen as it is now. The list has no
        /// times, and the kernel drops what it cached when one changes.
        times: HashMap<String, (Option<Fetch>, u64, i64)>,
    }

    struct Mount {
        base: String,
        cache: PathBuf,
        listed: Mutex<Listed>,
        next: AtomicU64,
    }

    static MOUNT: OnceLock<Mount> = OnceLock::new();

    fn now() -> i64 {
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|since| since.as_secs() as i64)
            .unwrap_or(0)
    }

    fn list(base: &str) -> Result<MountTree, String> {
        let files = CacheClient::new(base).list_files("")?;
        let objects = ObjectClient::new(base).list_objects("")?;
        Ok(MountTree::new(&files, &objects))
    }

    impl Mount {
        /// Look at the tree, read again when it is old. A cluster that does
        /// not answer leaves the last one in place.
        fn with<T>(&self, newest: bool, look: impl FnOnce(&mut Listed) -> T) -> T {
            let mut listed = self.listed.lock().unwrap_or_else(|err| err.into_inner());
            if newest || listed.read.elapsed() > FRESH {
                if let Ok(tree) = list(&self.base) {
                    listed.tree = tree;
                }
                listed.read = Instant::now();
            }
            look(&mut listed)
        }

        fn open(&self, path: &str) -> Result<File, c_int> {
            // A file that changed since the list has another digest now.
            for newest in [false, true] {
                let Some(fetch) = self.with(newest, |listed| listed.tree.fetch(path)) else {
                    return Err(libc::ENOENT);
                };
                if let Ok(file) = self.fetch(&fetch) {
                    return Ok(file);
                }
            }
            Err(libc::EIO)
        }

        /// The bytes, from the laptop's read cache or from the cluster.
        fn fetch(&self, fetch: &Fetch) -> Result<File, String> {
            let digest = match fetch {
                Fetch::Chunk { digest } => digest.clone(),
                Fetch::Object { key, digest } if digest.is_empty() => {
                    ObjectClient::new(&self.base).head_object(key)?.1
                }
                Fetch::Object { digest, .. } => digest.clone(),
            };
            if digest.is_empty() || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err("digest".to_string());
            }
            let kept = self.cache.join(&digest);
            if let Ok(file) = File::open(&kept) {
                return Ok(file);
            }
            let part = self.cache.join(format!(
                "{digest}.{}.{}",
                std::process::id(),
                self.next.fetch_add(1, Ordering::SeqCst)
            ));
            let got = match fetch {
                Fetch::Chunk { .. } => CacheClient::new(&self.base)
                    .get_chunk(&digest)
                    .and_then(|bytes| std::fs::write(&part, bytes).map_err(|err| err.to_string())),
                Fetch::Object { key, .. } => File::create(&part)
                    .map_err(|err| err.to_string())
                    .and_then(|mut file| ObjectClient::new(&self.base).copy_object(key, &mut file))
                    .and_then(|_| kluge_check::file_digest(&part).map_err(|err| err.to_string()))
                    .and_then(|found| if found == digest { Ok(()) } else { Err("changed".to_string()) }),
            };
            let got = got.and_then(|()| std::fs::rename(&part, &kept).map_err(|err| err.to_string()));
            if let Err(err) = got {
                let _ = std::fs::remove_file(&part);
                return Err(err);
            }
            File::open(&kept).map_err(|err| err.to_string())
        }

        fn stat(&self, path: &str) -> Option<libc::stat> {
            self.with(false, |listed| {
                let entry = listed.tree.entry(path)?.clone();
                let time = listed.times.entry(path.to_string()).or_insert((None, 0, 0));
                if time.2 == 0 || (&time.0, time.1) != (&entry.fetch, entry.size) {
                    // Later than the last one even within a second.
                    *time = (entry.fetch.clone(), entry.size, now().max(time.2 + 1));
                }
                let mut stat: libc::stat = unsafe { std::mem::zeroed() };
                let kind = if entry.dir { libc::S_IFDIR } else { libc::S_IFREG };
                stat.st_mode = kind | entry.mode as libc::mode_t;
                stat.st_nlink = if entry.dir { 2 } else { 1 };
                stat.st_size = entry.size as libc::off_t;
                stat.st_blocks = entry.size.div_ceil(512) as libc::blkcnt_t;
                stat.st_blksize = 65536;
                stat.st_uid = unsafe { libc::getuid() };
                stat.st_gid = unsafe { libc::getgid() };
                stat.st_mtime = time.2;
                stat.st_ctime = time.2;
                stat.st_atime = time.2;
                stat.st_birthtime = time.2;
                Some(stat)
            })
        }
    }

    /// `struct fuse_file_info` of FUSE 2.9. Only `fh` is used.
    #[repr(C)]
    struct FileInfo {
        flags: c_int,
        fh_old: libc::c_ulong,
        writepage: c_int,
        bits: u32,
        fh: u64,
        lock_owner: u64,
    }

    type Filler = unsafe extern "C" fn(*mut c_void, *const c_char, *const libc::stat, libc::off_t) -> c_int;
    type Unused = Option<unsafe extern "C" fn()>;

    /// The head of `struct fuse_operations`, API version 26, up to
    /// `readdir`. FUSE is told its size and treats the rest as absent. The
    /// operations that write are absent too, so the tree is read-only even
    /// without the mount option.
    #[repr(C)]
    struct Operations {
        getattr: unsafe extern "C" fn(*const c_char, *mut libc::stat) -> c_int,
        /// readlink, getdir, mknod, mkdir, unlink, rmdir, symlink, rename,
        /// link, chmod, chown, truncate, utime.
        to_open: [Unused; 13],
        open: unsafe extern "C" fn(*const c_char, *mut FileInfo) -> c_int,
        read: unsafe extern "C" fn(*const c_char, *mut c_char, usize, libc::off_t, *mut FileInfo) -> c_int,
        /// write, statfs, flush.
        to_release: [Unused; 3],
        release: unsafe extern "C" fn(*const c_char, *mut FileInfo) -> c_int,
        /// fsync, setxattr, getxattr, listxattr, removexattr, opendir.
        to_readdir: [Unused; 6],
        readdir: unsafe extern "C" fn(*const c_char, *mut c_void, Filler, libc::off_t, *mut FileInfo) -> c_int,
    }

    type FuseMain =
        unsafe extern "C" fn(c_int, *mut *mut c_char, *const Operations, usize, *mut c_void) -> c_int;

    /// The path FUSE asks about. A panic must not cross into C.
    fn asked(path: *const c_char, act: impl FnOnce(&Mount, &str) -> c_int) -> c_int {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let (Some(mount), Ok(path)) = (MOUNT.get(), unsafe { CStr::from_ptr(path) }.to_str()) else {
                return -libc::ENOENT;
            };
            act(mount, path)
        }))
        .unwrap_or(-libc::EIO)
    }

    unsafe extern "C" fn getattr(path: *const c_char, out: *mut libc::stat) -> c_int {
        asked(path, |mount, path| match mount.stat(path) {
            Some(stat) => {
                unsafe { *out = stat };
                0
            }
            None => -libc::ENOENT,
        })
    }

    unsafe extern "C" fn readdir(
        path: *const c_char,
        out: *mut c_void,
        fill: Filler,
        _offset: libc::off_t,
        _info: *mut FileInfo,
    ) -> c_int {
        asked(path, |mount, path| {
            let Some(names) = mount.with(false, |listed| listed.tree.list(path)) else {
                return -libc::ENOENT;
            };
            for name in [".", ".."].into_iter().map(str::to_string).chain(names) {
                let Ok(name) = CString::new(name) else { continue };
                if unsafe { fill(out, name.as_ptr(), std::ptr::null(), 0) } != 0 {
                    break;
                }
            }
            0
        })
    }

    unsafe extern "C" fn open(path: *const c_char, info: *mut FileInfo) -> c_int {
        asked(path, |mount, path| {
            if unsafe { (*info).flags } & libc::O_ACCMODE != libc::O_RDONLY {
                return -libc::EROFS;
            }
            match mount.open(path) {
                Ok(file) => {
                    unsafe { (*info).fh = Box::into_raw(Box::new(file)) as u64 };
                    0
                }
                Err(errno) => -errno,
            }
        })
    }

    unsafe extern "C" fn read(
        path: *const c_char,
        out: *mut c_char,
        size: usize,
        offset: libc::off_t,
        info: *mut FileInfo,
    ) -> c_int {
        asked(path, |_, _| {
            use std::os::unix::fs::FileExt;
            let file = unsafe { &*((*info).fh as *const File) };
            let out = unsafe { std::slice::from_raw_parts_mut(out as *mut u8, size) };
            let mut have = 0;
            while have < size {
                match file.read_at(&mut out[have..], offset as u64 + have as u64) {
                    Ok(0) => break,
                    Ok(n) => have += n,
                    Err(err) => return -err.raw_os_error().unwrap_or(libc::EIO),
                }
            }
            have as c_int
        })
    }

    unsafe extern "C" fn release(_path: *const c_char, info: *mut FileInfo) -> c_int {
        drop(unsafe { Box::from_raw((*info).fh as *mut File) });
        0
    }

    static OPERATIONS: Operations = Operations {
        getattr,
        to_open: [None; 13],
        open,
        read,
        to_release: [None; 3],
        release,
        to_readdir: [None; 6],
        readdir,
    };

    /// macFUSE is loaded here and not linked, so `kluge` runs on a Mac that
    /// does not have it.
    fn fuse_main() -> Option<FuseMain> {
        unsafe {
            let library = libc::dlopen(LIBRARY.as_ptr(), libc::RTLD_NOW);
            if library.is_null() {
                return None;
            }
            let found = libc::dlsym(library, c"fuse_main_real".as_ptr());
            (!found.is_null()).then(|| std::mem::transmute::<*mut c_void, FuseMain>(found))
        }
    }

    pub fn mount(base: &str, dir: &Path) -> (i32, String) {
        let Some(fuse_main) = fuse_main() else {
            return (1, "mount needs macFUSE. See https://macfuse.github.io".to_string());
        };
        // Say what is wrong here and not through a mount that shows nothing.
        let tree = match list(base) {
            Ok(tree) => tree,
            Err(err) => return (1, err),
        };
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
        let cache = PathBuf::from(home).join(".kluge").join("chunks");
        for dir in [cache.as_path(), dir] {
            if let Err(err) = std::fs::create_dir_all(dir) {
                return (1, format!("{}: {err}", dir.display()));
            }
        }
        let mount = Mount {
            base: base.to_string(),
            cache,
            listed: Mutex::new(Listed { tree, read: Instant::now(), times: HashMap::new() }),
            next: AtomicU64::new(0),
        };
        if MOUNT.set(mount).is_err() {
            return (1, "already mounted".to_string());
        }
        let Ok(at) = CString::new(dir.as_os_str().as_bytes()) else {
            return (1, "mount needs a directory".to_string());
        };
        // In the foreground. Finder's own files are refused, not looked up.
        let options = c"ro,fsname=kluge,volname=Kluge,noappledouble,noapplexattr";
        let words = [c"kluge", c"-f", c"-o", options, at.as_c_str()];
        let mut argv: Vec<*mut c_char> = words.iter().map(|word| word.as_ptr() as *mut c_char).collect();
        argv.push(std::ptr::null_mut());
        println!("{} is mounted read-only until Ctrl-C or umount", dir.display());
        let code = unsafe {
            // FUSE ends the mount on Ctrl-C only when nothing else has it.
            libc::signal(libc::SIGINT, libc::SIG_DFL);
            let size = std::mem::size_of::<Operations>();
            fuse_main(words.len() as c_int, argv.as_mut_ptr(), &OPERATIONS, size, std::ptr::null_mut())
        };
        if code == 0 {
            (0, String::new())
        } else {
            (1, format!("macFUSE did not mount {}", dir.display()))
        }
    }
}
