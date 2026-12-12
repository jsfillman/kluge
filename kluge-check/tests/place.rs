use kluge_check::{
    chunk_digest, gesture, gesture_out, serve_chunks, serve_objects, CacheClient, ObjectClient,
    Placement,
};

#[test]
fn a_drop_writes_one_cache_file_or_one_object_and_a_drag_fetches_one_key() {
    let cache = CacheClient::new(&serve_chunks());
    let objects = ObjectClient::new(&serve_objects());
    let root = "/scratch/team";
    let source = b"fn main() {}";
    gesture(
        source,
        "/scratch/team/work/main.py",
        Placement::Cache,
        root,
        &cache,
        &objects,
    )
    .unwrap();
    let files = cache.list_files("/scratch/team/work/").unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].digest, chunk_digest(source));
    assert_eq!(cache.get_chunk(&chunk_digest(source)).unwrap(), source);

    objects.put_object("/scratch/team/other.bin", b"leave-me").unwrap();
    let output = b"tensor";
    gesture(
        output,
        "/scratch/team/work/out/a.pt",
        Placement::Object,
        root,
        &cache,
        &objects,
    )
    .unwrap();
    assert_eq!(objects.get_object("/scratch/team/work/out/a.pt").unwrap(), output);
    let listed = objects.list_objects("/scratch/team/").unwrap();
    assert_eq!(listed.len(), 2);

    let local = std::env::temp_dir().join(format!("kluge-drag-{}", std::process::id()));
    let _ = std::fs::remove_file(&local);
    gesture_out("/scratch/team/work/out/a.pt", &local, &objects).unwrap();
    assert_eq!(std::fs::read(&local).unwrap(), output);
    assert!(gesture(b"nope", "/tmp/nope", Placement::Cache, root, &cache, &objects).is_err());
    let _ = std::fs::remove_file(local);
}
