use kluge_check::{
    chunk_digest, lex, publish, resolve, serve_chunks, serve_objects, CacheClient, ObjectClient, Placement,
};

fn spec() -> kluge_check::Spec {
    resolve(
        &[],
        &lex("run train.py\non 1 h100\nfor 1h\nname sample\ndir /scratch/team/work\ninto /scratch/team/work/out\n").unwrap(),
        &[],
    )
    .unwrap()
}

#[test]
fn publish_keeps_cache_and_objects_and_skips_the_checkpoint() {
    let cache = CacheClient::new(&serve_chunks());
    let objects = ObjectClient::new(&serve_objects());
    let source = b"print(1)";
    let output = b"tensor";
    let manifest = publish(
        &spec(),
        &[
            ("/scratch/team/work/main.py", source.len() as u64, Some(source.as_slice())),
            ("/scratch/team/work/out/a.pt", output.len() as u64, Some(output.as_slice())),
            ("/scratch/team/checkpoint.pt", 99, None),
        ],
        &cache,
        &objects,
    )
    .unwrap();
    assert!(manifest.iter().any(|entry| {
        entry.path == "/scratch/team/work/main.py"
            && entry.placement == Placement::Cache
            && entry.digest == chunk_digest(source)
    }));
    assert!(manifest.iter().any(|entry| {
        entry.path == "/scratch/team/work/out/a.pt"
            && entry.placement == Placement::Object
            && entry.digest == chunk_digest(output)
    }));
    assert!(manifest.iter().all(|entry| entry.path != "/scratch/team/checkpoint.pt"));
    let files = cache.list_files("/scratch/team/work/").unwrap();
    assert!(files.iter().any(|file| file.path == "/scratch/team/work/main.py" && file.digest == chunk_digest(source)));
    assert_eq!(
        cache.get_chunk(&chunk_digest(source)).unwrap(),
        source
    );
    assert_eq!(objects.get_object("/scratch/team/work/out/a.pt").unwrap(), output);
    let listed = objects.list_objects("/scratch/team/work/out/").unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].digest, chunk_digest(output));
}
