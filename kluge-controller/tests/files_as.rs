//! E27-T3: the controller touches a user's files only as that user. These
//! change uids, so they run as root on Linux: deploy/local/test-linux.sh
#![cfg(target_os = "linux")]
use kluge_check::{lex, resolve, Person, Spec};
use kluge_controller::{check_dirs, close_root, make_home, prepare_dirs, Body, TeamStore};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

const VISION: u32 = 30001;

fn person(user: &str, uid: u32, groups: &[u32], root: &Path) -> Person {
    Person {
        user: user.to_string(),
        uid,
        gid: uid,
        groups: std::iter::once(uid).chain(groups.iter().copied()).collect(),
        home: Some(root.join("home").join(user).display().to_string()),
        shared: false,
    }
}

struct Tree {
    root: PathBuf,
    ada: Person,
    bo: Person,
    cy: Person,
    store: TeamStore,
}

/// ada and bo are in vision, cy is not. The root is open to all, as a new
/// volume often is.
fn tree(name: &str) -> Tree {
    let root = std::env::temp_dir().join(format!("kluge-as-{name}"));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o777)).unwrap();
    close_root(&root).unwrap();
    let store = TeamStore::open(&root, 1 << 20);
    let people = [("ada", 20001, &[VISION][..]), ("bo", 20002, &[VISION][..]), ("cy", 20003, &[][..])]
        .map(|(user, uid, groups)| person(user, uid, groups, &root));
    for one in &people {
        make_home(&root, one).unwrap();
    }
    let [ada, bo, cy] = people;
    Tree { root, ada, bo, cy, store }
}

fn mode(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().mode() & 0o7777
}

fn spec(dir: &str, into: &str) -> Spec {
    resolve(&[], &lex(&format!("run t\nfor 1h\ndir {dir}\ninto {into}\n")).unwrap(), &[]).unwrap()
}

/// What a run would leave: a file made with the run's ids and umask.
fn leave(path: &Path, who: &Person) {
    std::fs::write(path, "a secret").unwrap();
    std::os::unix::fs::chown(path, Some(who.uid), Some(who.gid)).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(if who.shared { 0o640 } else { 0o600 })).unwrap();
}

impl Tree {
    fn at(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    fn call(&self, who: Option<&Person>, method: &str, path: &str, body: &[u8]) -> (u16, String) {
        let mut body = body;
        let reply = self.store.handle(method, path, None, &mut body, who);
        let text = match reply.body {
            Body::Bytes(bytes) => String::from_utf8_lossy(&bytes).to_string(),
            Body::File(mut file, _) => {
                let mut text = String::new();
                std::io::Read::read_to_string(&mut file, &mut text).unwrap();
                text
            }
        };
        (reply.status, text)
    }

    fn put(&self, who: &Person, rel: &str, bytes: &[u8]) -> (u16, String) {
        let digest = kluge_check::chunk_digest(bytes);
        assert_eq!(self.call(Some(who), "PUT", &format!("/chunks/{digest}"), bytes).0, 200);
        let record = format!(r#"{{"digest":"{digest}","size":{},"mode":"755"}}"#, bytes.len());
        self.call(Some(who), "PUT", &format!("/files/{rel}"), record.as_bytes())
    }

    /// ada's run, with its `into` made and one file in it.
    fn ran(&self, shared: bool) -> Person {
        let mut who = self.ada.clone();
        if shared {
            (who.gid, who.shared) = (VISION, true);
        }
        let (dir, into) = (self.at("home/ada"), self.at("home/ada/deep/out"));
        let spec = spec(dir.to_str().unwrap(), into.to_str().unwrap());
        assert!(check_dirs(&spec, &self.root, &who).is_empty());
        prepare_dirs(&spec, &self.root, &who).unwrap();
        self.store.remember("t-1", spec.dir.as_deref(), spec.into.as_deref());
        leave(&into.join("model.pt"), &who);
        leave(&dir.join("notes.txt"), &self.ada);
        who
    }
}

#[test]
fn a_home_is_its_users_and_cannot_be_moved() {
    let tree = tree("home");
    let home = std::fs::metadata(tree.at("home/ada")).unwrap();
    assert_eq!((home.uid(), home.gid(), home.mode() & 0o7777), (20001, 20001, 0o711));
    assert_eq!(std::fs::metadata(tree.at("home")).unwrap().uid(), 0);
    assert_eq!(mode(&tree.root), 0o1777);
    assert_eq!(mode(&tree.at(".kluge-cache")), 0o700);
    // A second time changes nothing. Somebody else's is refused.
    make_home(&tree.root, &tree.ada).unwrap();
    let thief = person("ada", 20009, &[], &tree.root);
    assert!(make_home(&tree.root, &thief).is_err());
}

#[test]
fn a_private_run_is_offered_to_its_owner_and_an_admin() {
    let tree = tree("private");
    tree.ran(false);
    assert_eq!(mode(&tree.at("home/ada/deep/out")) & 0o077, 0);
    for who in [Some(&tree.ada), None] {
        assert!(tree.call(who, "GET", "/files", b"").1.contains("notes.txt"));
        assert!(tree.call(who, "GET", "/objects", b"").1.contains("model.pt"));
        assert_eq!(tree.call(who, "GET", "/objects/home/ada/deep/out/model.pt", b""), (200, "a secret".to_string()));
    }
    let digest = kluge_check::chunk_digest(b"a secret");
    for who in [&tree.bo, &tree.cy] {
        assert_eq!(tree.call(Some(who), "GET", "/files", b"").1, "[]");
        assert_eq!(tree.call(Some(who), "GET", "/objects", b"").1, "[]");
        assert_eq!(tree.call(Some(who), "GET", "/runs/t-1/outputs", b"").1, "[]");
        assert_eq!(tree.call(Some(who), "GET", "/objects/home/ada/deep/out/model.pt", b"").0, 404);
        assert_eq!(tree.call(Some(who), "HEAD", "/objects/home/ada/deep/out/model.pt", b"").0, 404);
        // The digest is remembered from ada's listing. Knowing it is not enough.
        assert_eq!(tree.call(Some(who), "GET", &format!("/chunks/{digest}"), b"").0, 404);
    }
}

#[test]
fn a_shared_run_is_offered_to_its_group_and_nothing_beside_it() {
    let tree = tree("shared");
    tree.ran(true);
    let out = std::fs::metadata(tree.at("home/ada/deep/out")).unwrap();
    assert_eq!((out.gid(), out.mode() & 0o7777), (VISION, 0o2750));
    assert_eq!(mode(&tree.at("home/ada/deep")), 0o711);
    assert_eq!(tree.call(Some(&tree.bo), "GET", "/objects/home/ada/deep/out/model.pt", b""), (200, "a secret".to_string()));
    assert!(tree.call(Some(&tree.bo), "GET", "/runs/t-1/outputs", b"").1.contains("model.pt"));
    assert_eq!(tree.call(Some(&tree.bo), "GET", "/files", b"").1, "[]", "notes.txt is ada's alone");
    assert_eq!(tree.call(Some(&tree.cy), "GET", "/objects", b"").1, "[]");
    assert_eq!(tree.call(Some(&tree.cy), "GET", "/objects/home/ada/deep/out/model.pt", b"").0, 404);
}

#[test]
fn a_file_is_written_as_its_writer() {
    let tree = tree("write");
    let (status, why) = tree.put(&tree.ada, "home/ada/src/train.py", b"print(1)");
    assert_eq!(status, 200, "{why}");
    let file = std::fs::metadata(tree.at("home/ada/src/train.py")).unwrap();
    assert_eq!((file.uid(), file.gid(), file.mode() & 0o777), (20001, 20001, 0o700));
    assert_eq!(std::fs::metadata(tree.at("home/ada/src")).unwrap().mode() & 0o777, 0o700);
    for rel in ["home/ada/src/train.py", "home/ada/new.py", "home/new"] {
        assert_eq!(tree.put(&tree.bo, rel, b"mine now").0, 403, "{rel}");
        assert_eq!(tree.call(Some(&tree.bo), "PUT", &format!("/objects/{rel}"), b"mine now").0, 403, "{rel}");
    }
    assert_eq!(std::fs::read(tree.at("home/ada/src/train.py")).unwrap(), b"print(1)");
}

#[test]
fn a_run_cannot_name_somebody_elses_directory() {
    let tree = tree("dirs");
    tree.ran(false);
    let path = |rel: &str| tree.at(rel).display().to_string();
    let codes = |who: &Person, dir: &str, into: &str| -> Vec<String> {
        check_dirs(&spec(&path(dir), &path(into)), &tree.root, who)
            .iter()
            .map(|item| serde_json::to_value(item.code).unwrap().as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(codes(&tree.bo, "home/bo", "home/bo/new/out"), Vec::<String>::new());
    assert_eq!(codes(&tree.bo, "home/ada", "home/bo"), ["path.denied"]);
    assert_eq!(codes(&tree.bo, "home/bo", "home/ada/deep/out"), ["path.denied"]);
    assert_eq!(codes(&tree.bo, "home/bo", "home/ada/more"), ["path.denied"]);
    // A link out of bo's own home does not help.
    std::os::unix::fs::symlink(tree.at("home/ada"), tree.at("home/bo/link")).unwrap();
    assert_eq!(codes(&tree.bo, "home/bo", "home/bo/link/x"), ["path.denied"]);
    assert!(prepare_dirs(&spec(&path("home/bo"), &path("home/bo/link/x")), &tree.root, &tree.bo).is_err());
    std::os::unix::fs::symlink("/etc", tree.at("home/bo/etc")).unwrap();
    assert_eq!(codes(&tree.bo, "home/bo", "home/bo/etc/x"), ["path.escape"]);
    assert!(!tree.at("home/ada/x").exists());
}

#[test]
fn the_thread_is_itself_again_afterwards() {
    let tree = tree("after");
    tree.ran(true);
    tree.call(Some(&tree.bo), "GET", "/files", b"");
    tree.put(&tree.bo, "home/ada/no", b"x");
    let probe = tree.at("probe");
    std::fs::write(&probe, "x").unwrap();
    assert_eq!(std::fs::metadata(&probe).unwrap().uid(), 0);
    assert!(std::fs::read(tree.at("home/ada/notes.txt")).is_ok());
}
