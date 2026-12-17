use kluge_check::{chunk_digest, serve_objects, ObjectClient};

#[test]
fn one_object_round_trips_without_the_rest_of_the_prefix() {
    let client = ObjectClient::new(&serve_objects());
    client.put_object("results/a.pt", b"weights-a").unwrap();
    client.put_object("results/b.pt", b"weights-b").unwrap();
    client.put_object("other/c.pt", b"weights-c").unwrap();
    assert_eq!(client.get_object("results/a.pt").unwrap(), b"weights-a");
    let got = client.get_object("results/a.pt").unwrap();
    assert!(!got.windows(9).any(|window| window == b"weights-b"));
    let (size, digest) = client.head_object("results/a.pt").unwrap();
    assert_eq!(size, b"weights-a".len() as u64);
    assert_eq!(digest, chunk_digest(b"weights-a"));
    let listed = client.list_objects("results/").unwrap();
    let keys: Vec<_> = listed.iter().map(|item| item.key.as_str()).collect();
    assert_eq!(keys, ["results/a.pt", "results/b.pt"]);
    assert!(listed.iter().any(|item| item.digest == chunk_digest(b"weights-a") && item.size == 9));
    let raw = client.list_objects_raw("results/").unwrap();
    assert!(!raw.contains("weights-a"), "{raw}");
    assert!(!raw.contains("weights-b"), "{raw}");
}
