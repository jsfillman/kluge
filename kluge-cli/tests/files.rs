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
