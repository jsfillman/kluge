use kluge_check::{classify, lex, resolve, Placement};

fn spec() -> kluge_check::Spec {
    resolve(
        &[],
        &lex("run train.py\non 1 h100\nfor 1h\ndir /scratch/team/work\ninto /scratch/team/work/out\n").unwrap(),
        &[],
    )
    .unwrap()
}

fn files() -> Vec<(&'static str, u64)> {
    let gib = 1024 * 1024 * 1024;
    vec![
        ("/scratch/team/work/main.py", 100),
        ("/scratch/team/work/out/a.pt", 10),
        ("/scratch/team/work/big.bin", gib + 1),
        ("/scratch/team/work/exact.bin", gib),
        ("/scratch/team/checkpoint.pt", 100),
    ]
}

#[test]
fn classify_splits_cache_object_and_omitted() {
    let got = classify(&spec(), &files(), None);
    let place = |path| {
        got.iter()
            .find(|(item, _)| item == path)
            .map(|(_, place)| *place)
    };
    assert_eq!(place("/scratch/team/work/main.py"), Some(Placement::Cache));
    assert_eq!(place("/scratch/team/work/out/a.pt"), Some(Placement::Object));
    assert_eq!(place("/scratch/team/work/big.bin"), Some(Placement::Object));
    assert_eq!(place("/scratch/team/work/exact.bin"), Some(Placement::Cache));
    assert_eq!(
        place("/scratch/team/checkpoint.pt"),
        Some(Placement::Omitted)
    );
}
