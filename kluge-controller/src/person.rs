//! Acting on the team root as the caller. See docs/spec/identity.md "Files".
//!
//! The kernel keeps the ids it checks files with for each thread. While
//! they are the caller's, the filesystem decides, and a link that is
//! swapped in under the controller leads nowhere the caller could not go.
use kluge_check::{Code, Diagnostic, Person, Spec};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

#[cfg(target_os = "linux")]
mod ids {
    use std::cell::Cell;

    thread_local!(static ACTING: Cell<bool> = const { Cell::new(false) });

    pub fn acting() -> bool {
        ACTING.with(Cell::get)
    }

    /// The ids this thread had, put back when this is dropped.
    pub struct Held {
        uid: u32,
        gid: u32,
        groups: Vec<libc::gid_t>,
        acting: bool,
    }

    // glibc's setgroups changes every thread. The bare call changes one.
    fn set_groups(groups: &[libc::gid_t]) -> bool {
        unsafe { libc::syscall(libc::SYS_setgroups, groups.len(), groups.as_ptr()) == 0 }
    }

    /// An id that cannot be is refused, and the call answers the present one.
    fn now() -> (u32, u32) {
        unsafe { (libc::setfsuid(u32::MAX) as u32, libc::setfsgid(u32::MAX) as u32) }
    }

    pub fn change(uid: u32, gid: u32, groups: &[u32], acting: bool) -> Result<Held, String> {
        let mut had = vec![0; unsafe { libc::getgroups(0, std::ptr::null_mut()) }.max(0) as usize];
        if !had.is_empty() {
            unsafe { libc::getgroups(had.len() as i32, had.as_mut_ptr()) };
        }
        let (had_uid, had_gid) = now();
        let held = Held { uid: had_uid, gid: had_gid, groups: had, acting: ACTING.with(|cell| cell.replace(acting)) };
        let grouped = set_groups(groups);
        unsafe {
            libc::setfsgid(gid);
            libc::setfsuid(uid);
        }
        // These calls do not say when they fail.
        if !grouped || now() != (uid, gid) {
            return Err(format!("the controller cannot act as uid {uid}. It needs root, SETUID, and SETGID"));
        }
        Ok(held)
    }

    impl Drop for Held {
        fn drop(&mut self) {
            unsafe {
                libc::setfsuid(self.uid);
                libc::setfsgid(self.gid);
            }
            set_groups(&self.groups);
            ACTING.with(|cell| cell.set(self.acting));
        }
    }
}

/// Do `work` with this person's ids, or as the controller when it is nobody's.
#[cfg(target_os = "linux")]
pub fn as_person<T>(who: Option<&Person>, work: impl FnOnce() -> T) -> Result<T, String> {
    let _held = match who {
        Some(who) => Some(ids::change(who.uid, who.gid, &who.groups, true)?),
        None => None,
    };
    Ok(work())
}

/// Do `work` on the controller's own files, from inside `as_person`.
#[cfg(target_os = "linux")]
pub fn as_controller<T>(work: impl FnOnce() -> T) -> T {
    if !ids::acting() {
        return work();
    }
    let (uid, gid) = unsafe { (libc::geteuid(), libc::getegid()) };
    let _held = ids::change(uid, gid, &[], false).expect("the controller's own ids");
    work()
}

// Only Linux has ids for one thread. Elsewhere the controller runs in tests.
#[cfg(not(target_os = "linux"))]
pub fn as_person<T>(_who: Option<&Person>, work: impl FnOnce() -> T) -> Result<T, String> {
    Ok(work())
}

#[cfg(not(target_os = "linux"))]
pub fn as_controller<T>(work: impl FnOnce() -> T) -> T {
    work()
}

/// Whether this thread has a caller's ids.
#[cfg(target_os = "linux")]
pub fn is_acting() -> bool {
    ids::acting()
}

#[cfg(not(target_os = "linux"))]
pub fn is_acting() -> bool {
    false
}

/// Whether this thread's ids can use a path this way.
fn can(path: &Path, want: i32) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return false };
    unsafe { libc::faccessat(libc::AT_FDCWD, path.as_ptr(), want, libc::AT_EACCESS) == 0 }
}

fn chmod(path: &Path, mode: u32) -> std::io::Result<()> {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

/// Make the team root safe to keep homes in. What it could not do, it says.
pub fn close_root(root: &Path) -> Result<(), String> {
    let said = |err: std::io::Error| format!("{}: {err}. Accounts need a team root where root is root", root.display());
    let mode = std::fs::metadata(root).map_err(said)?.mode() & 0o7777;
    if mode & 0o022 != 0 && mode & 0o1000 == 0 {
        chmod(root, mode | 0o1000).map_err(said)?;
    }
    for (name, mode) in [("home", 0o755), (".kluge-cache", 0o700)] {
        let path = root.join(name);
        match std::fs::create_dir(&path) {
            Err(err) if err.kind() != std::io::ErrorKind::AlreadyExists => return Err(said(err)),
            _ => {}
        }
        let meta = std::fs::symlink_metadata(&path).map_err(said)?;
        if !meta.is_dir() {
            return Err(format!("{} is not a directory", path.display()));
        }
        // Whoever made `home` before this could rename what is in it.
        std::os::unix::fs::lchown(&path, Some(0), Some(0)).map_err(said)?;
        chmod(&path, mode).map_err(said)?;
    }
    Ok(())
}

/// Make a user's home, as the controller. `close_root` has been done.
pub fn make_home(root: &Path, who: &Person) -> Result<(), String> {
    let Some(home) = &who.home else { return Ok(()) };
    let path = root.join("home").join(&who.user);
    let said = |err: std::io::Error| format!("{home}: {err}");
    match std::fs::create_dir(&path) {
        Ok(()) => {
            std::os::unix::fs::lchown(&path, Some(who.uid), Some(who.uid)).map_err(said)?;
            chmod(&path, 0o711).map_err(said)
        }
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
            let meta = std::fs::symlink_metadata(&path).map_err(said)?;
            if meta.is_dir() && meta.uid() == who.uid {
                Ok(())
            } else {
                Err(format!("{home} is not {}'s", who.user))
            }
        }
        Err(err) => Err(said(err)),
    }
}

/// The nearest part of a path that exists. It may be the path.
fn nearest(path: &Path) -> &Path {
    path.ancestors().find(|up| up.symlink_metadata().is_ok()).unwrap_or(path)
}

/// Whether this person can read `dir`, and write `into` or make it.
pub fn check_dirs(spec: &Spec, root: &Path, who: &Person) -> Vec<Diagnostic> {
    let real_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let look = || {
        let mut found = Vec::new();
        let mut look_at = |text: &str, path: &Path, want: i32, why: &str| {
            let refused = match path.canonicalize() {
                Ok(real) if !real.starts_with(&real_root) => Some((Code::PathEscape, "this leaves the team root")),
                Ok(_) if can(path, want) => None,
                _ => Some((Code::PathDenied, why)),
            };
            found.extend(refused.map(|(code, why)| kluge_check::refusal_of(code, why, text)));
        };
        if let Some(dir) = spec.dir.as_deref() {
            look_at(dir, Path::new(dir), libc::R_OK | libc::X_OK, "you cannot read this directory");
        }
        if let Some(into) = spec.into.as_deref() {
            look_at(into, nearest(Path::new(into)), libc::W_OK | libc::X_OK, "you cannot write this directory");
        }
        found
    };
    as_person(Some(who), look).unwrap_or_else(|why| vec![kluge_check::refusal_of(Code::PathDenied, &why, "dir")])
}

/// Make `into`, and open the way to it for the groups a run names. All of
/// it as the owner, so only the owner's own directories change.
pub fn prepare_dirs(spec: &Spec, root: &Path, who: &Person) -> Result<(), String> {
    let Some(into) = spec.into.as_deref().map(PathBuf::from) else { return Ok(()) };
    let real_root = root.canonicalize().map_err(|err| err.to_string())?;
    let work = || -> std::io::Result<()> {
        let refuse = |why: &str| Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, why));
        if !nearest(&into).canonicalize()?.starts_with(&real_root) {
            return refuse("it leaves the team root");
        }
        if !into.exists() {
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&into)?;
        }
        let real = into.canonicalize()?;
        if !real.starts_with(&real_root) || !can(&real, libc::W_OK | libc::X_OK) {
            return refuse("it is not a directory you can write");
        }
        if !who.shared {
            return Ok(());
        }
        let owned = |path: &Path| std::fs::metadata(path).ok().filter(|meta| meta.uid() == who.uid);
        for up in real.ancestors().skip(1).take_while(|up| *up != real_root) {
            if let Some(meta) = owned(up) {
                chmod(up, meta.mode() & 0o7777 | 0o011)?;
            }
        }
        if let Some(meta) = owned(&real) {
            std::os::unix::fs::chown(&real, None, Some(who.gid))?;
            chmod(&real, meta.mode() & 0o7777 | 0o2050)?;
        }
        Ok(())
    };
    as_person(Some(who), work)?.map_err(|err| format!("{}: {err}", into.display()))
}
