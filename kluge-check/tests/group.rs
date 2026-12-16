//! E27-T2: the `group` phrase.
use kluge_check::{lex, match_phrase, render_sentence, resolve, Match};

#[test]
fn group_is_a_phrase_with_its_own_letter() {
    for token in ["g", "gr", "group", "--group"] {
        assert_eq!(match_phrase(token), Match::One("group"), "{token}");
    }
}

#[test]
fn a_sentence_carries_its_groups() {
    let phrases = lex("run t.py\non 1 h100\nfor 1h\ngroup vision nlp\n").unwrap();
    let spec = resolve(&[], &phrases, &[]).unwrap();
    assert!(render_sentence(&spec).contains("group vision nlp\n"), "{}", render_sentence(&spec));
    let sent = serde_json::to_value(&spec).unwrap();
    assert_eq!(sent["group"], serde_json::json!(["vision", "nlp"]));
    // A spec from before the phrase is private.
    let mut old = sent.clone();
    old.as_object_mut().unwrap().remove("group");
    let old: kluge_check::Spec = serde_json::from_value(old).unwrap();
    assert!(!render_sentence(&old).contains("group"));
}

#[test]
fn a_later_layer_replaces_the_groups() {
    let layer = |text: &str| lex(text).unwrap();
    let spec = resolve(&layer("group vision\n"), &layer("run t.py\nfor 1h\n"), &layer("group nlp\n")).unwrap();
    assert!(render_sentence(&spec).contains("group nlp\n"));
}

#[test]
fn group_with_no_group_is_private_again() {
    let layer = |text: &str| lex(text).unwrap();
    let spec = resolve(&layer("group vision\n"), &layer("run t.py\nfor 1h\n"), &layer("group\n")).unwrap();
    assert!(!render_sentence(&spec).contains("group"), "{}", render_sentence(&spec));
}
