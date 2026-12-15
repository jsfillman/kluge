use kluge_check::{chunk_digest, serve_chunks, CacheClient};
use kluge_cli::{main_with, materialize};

fn args(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_string()).collect()
}

#[test]
fn files_fill_a_directory_and_write_back_one_change() {
    let base = serve_chunks();
    let client = CacheClient::new(&base);
    let hello = b"hello";
    let same = b"same";
    client.put_chunk(&chunk_digest(hello), hello).unwrap();
    client.put_file("main.py", &chunk_digest(hello), hello.len() as u64, "644").unwrap();
    client.put_chunk(&chunk_digest(same), same).unwrap();
    client.put_file("lib.rs", &chunk_digest(same), same.len() as u64, "644").unwrap();

    let root = std::env::temp_dir().join(format!("kluge-files-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("work");
    let local = root.join("chunks");
    let first = materialize(&dir, &local, &base).unwrap();
    assert_eq!(first.downloaded, 2);
    assert_eq!(std::fs::read(dir.join("main.py")).unwrap(), hello);
    let second = materialize(&dir, &local, &base).unwrap();
    assert_eq!(second.downloaded, 0);
    std::fs::write(dir.join("main.py"), b"hello!").unwrap();
    let third = materialize(&dir, &local, &base).unwrap();
    assert_eq!(third.uploaded, 1);
    let files = client.list_files("").unwrap();
    assert!(files.iter().any(|file| file.path == "lib.rs" && file.digest == chunk_digest(same)));
    assert!(files
        .iter()
        .any(|file| file.path == "main.py" && file.digest == chunk_digest(b"hello!")));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn files_is_an_exact_word() {
    let (code, out) = main_with(&args(&["kluge", "fil"]), None);
    assert_ne!(code, 0, "{out}");
}

struct Pair {
    client: CacheClient,
    base: String,
    dir: std::path::PathBuf,
    local: std::path::PathBuf,
}

/// `main.py` on both sides, as the last `kluge files` left it.
fn pair(name: &str) -> Pair {
    let base = serve_chunks();
    let client = CacheClient::new(&base);
    let root = std::env::temp_dir().join(format!("kluge-files-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let pair = Pair { client, base, dir: root.join("work"), local: root.join("chunks") };
    pair.remote(b"one");
    materialize(&pair.dir, &pair.local, &pair.base).unwrap();
    pair
}

impl Pair {
    fn remote(&self, bytes: &[u8]) {
        self.client.put_chunk(&chunk_digest(bytes), bytes).unwrap();
        self.client.put_file("main.py", &chunk_digest(bytes), bytes.len() as u64, "644").unwrap();
    }
    fn digest(&self) -> String {
        self.client.list_files("").unwrap()[0].digest.clone()
    }
}

/// E19-T9: a run changed the file. The laptop's older copy does not win.
#[test]
fn a_file_the_cluster_changed_comes_home() {
    let pair = pair("newer");
    pair.remote(b"two, from a run");
    let report = materialize(&pair.dir, &pair.local, &pair.base).unwrap();
    assert_eq!(std::fs::read(pair.dir.join("main.py")).unwrap(), b"two, from a run");
    assert_eq!(pair.digest(), chunk_digest(b"two, from a run"));
    assert_eq!(report.uploaded, 0);
}

/// E19-T9: changed on both sides. Neither is overwritten.
#[test]
fn a_file_changed_on_both_sides_is_left_alone_and_named() {
    let pair = pair("both");
    pair.remote(b"two, from a run");
    std::fs::write(pair.dir.join("main.py"), b"two, from the laptop").unwrap();
    for _ in 0..2 {
        let report = materialize(&pair.dir, &pair.local, &pair.base).unwrap();
        assert_eq!(report.conflicts, ["main.py"]);
        assert_eq!(std::fs::read(pair.dir.join("main.py")).unwrap(), b"two, from the laptop");
        assert_eq!(pair.digest(), chunk_digest(b"two, from a run"));
    }
    let (code, out) = main_with(&args(&["kluge", "files", pair.dir.to_str().unwrap()]), Some(&pair.base));
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("main.py"), "{out}");
}
