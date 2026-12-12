use kluge_check::{chunk_digest, serve_chunks, CacheClient};

#[test]
fn a_chunk_is_stored_once_and_fetched_whole() {
    let bytes = b"hello world";
    let digest = chunk_digest(bytes);
    let client = CacheClient::new(&serve_chunks());
    client.put_chunk(&digest, bytes).unwrap();
    client.put_chunk(&digest, bytes).unwrap();
    assert_eq!(client.get_chunk(&digest).unwrap(), bytes);
    assert!(client.put_chunk(&digest, b"not the chunk").is_err());
}

#[test]
fn a_stopped_put_resumes_until_the_digest_matches() {
    let bytes = b"abcdefghij";
    let digest = chunk_digest(bytes);
    let client = CacheClient::new(&serve_chunks());
    client.put_range(&digest, 0, bytes.len() as u64, &bytes[..4]).unwrap();
    assert!(client.get_chunk(&digest).is_err());
    client
        .put_range(&digest, 4, bytes.len() as u64, &bytes[4..])
        .unwrap();
    assert_eq!(client.get_chunk(&digest).unwrap(), bytes);
}

#[test]
fn file_records_list_metadata_and_not_bodies() {
    let bytes = b"abcdefghij-unique-body";
    let digest = chunk_digest(bytes);
    let client = CacheClient::new(&serve_chunks());
    client.put_chunk(&digest, bytes).unwrap();
    client.put_file("src/main.py", &digest, bytes.len() as u64, "644").unwrap();
    client.put_file("src/lib.rs", &digest, bytes.len() as u64, "644").unwrap();
    client.put_file("notes/a.txt", &digest, bytes.len() as u64, "644").unwrap();
    let listed = client.list_files("src/").unwrap();
    let paths: Vec<_> = listed.iter().map(|file| file.path.as_str()).collect();
    assert_eq!(paths, ["src/lib.rs", "src/main.py"]);
    assert!(listed.iter().all(|file| file.digest == digest && file.size == bytes.len() as u64 && file.mode == "644"));
    let raw = client.list_files_raw("src/").unwrap();
    assert!(!raw.contains("abcdefghij-unique-body"), "{raw}");
}
