//! E19-T7: the pure part of the mount. What is listed, and the one thing
//! that opening a file fetches.
use kluge_check::{FileMeta, ObjectMeta};
use kluge_cli::{main_with, Fetch, MountTree};

fn tree() -> MountTree {
    let files: Vec<FileMeta> = serde_json::from_str(
        r#"[{"path":"proj/train.py","digest":"aaa","size":8,"mode":"644"},
            {"path":"proj/run me.sh","digest":"bbb","size":21,"mode":"755"},
            {"path":"readme","digest":"ccc","size":3,"mode":"600"}]"#,
    )
    .unwrap();
    let objects: Vec<ObjectMeta> = serde_json::from_str(
        r#"[{"key":"proj/results/a.pt","size":7,"digest":"ddd"},
            {"key":"proj/results/huge.pt","size":5000000000,"digest":""}]"#,
    )
    .unwrap();
    MountTree::new(&files, &objects)
}

#[test]
fn a_directory_lists_its_files_and_object_names() {
    let tree = tree();
    assert_eq!(tree.list("/").unwrap(), ["proj", "readme"]);
    assert_eq!(tree.list("/proj").unwrap(), ["results", "run me.sh", "train.py"]);
    assert_eq!(tree.list("/proj/results").unwrap(), ["a.pt", "huge.pt"]);
    assert_eq!(tree.list("/proj/train.py"), None);
    assert_eq!(tree.list("/nowhere"), None);
}

#[test]
fn an_entry_is_read_only_and_has_its_size() {
    let tree = tree();
    assert_eq!(tree.entry("/proj").map(|entry| (entry.dir, entry.mode)), Some((true, 0o555)));
    assert_eq!(tree.entry("/proj/train.py").map(|entry| (entry.size, entry.mode)), Some((8, 0o444)));
    assert_eq!(tree.entry("/proj/run me.sh").map(|entry| entry.mode), Some(0o555));
    assert_eq!(tree.entry("/proj/results/huge.pt").map(|entry| entry.size), Some(5_000_000_000));
    assert!(tree.entry("/.DS_Store").is_none());
}

#[test]
fn opening_one_file_fetches_that_one_thing() {
    let tree = tree();
    assert_eq!(tree.fetch("/proj/train.py"), Some(Fetch::Chunk { digest: "aaa".into() }));
    assert_eq!(
        tree.fetch("/proj/results/a.pt"),
        Some(Fetch::Object { key: "proj/results/a.pt".into(), digest: "ddd".into() })
    );
    assert_eq!(tree.fetch("/proj"), None);
    assert_eq!(tree.fetch("/nowhere"), None);
}

#[test]
fn a_name_that_leaves_the_mount_is_not_in_it() {
    let files: Vec<FileMeta> =
        serde_json::from_str(r#"[{"path":"../up","digest":"a","size":1,"mode":"644"},{"path":"/abs","digest":"a","size":1,"mode":"644"}]"#)
            .unwrap();
    assert_eq!(MountTree::new(&files, &[]).list("/").unwrap(), Vec::<String>::new());
}

#[test]
fn mount_is_an_exact_word_and_needs_a_cluster_and_a_directory() {
    let run = |parts: &[&str], api: Option<&str>| {
        main_with(&parts.iter().map(|part| part.to_string()).collect::<Vec<_>>(), api)
    };
    assert_eq!(run(&["kluge", "mount", "x"], None), (1, "mount needs a cluster".to_string()));
    assert_eq!(run(&["kluge", "mount"], Some("127.0.0.1:1")), (1, "mount needs a directory".to_string()));
    let (code, out) = run(&["kluge", "moun", "x"], None);
    assert_ne!(code, 0);
    assert!(!out.contains("mount needs"), "{out}");
}
