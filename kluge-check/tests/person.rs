//! E27-T3: a pod runs as its owner.
use kluge_check::{lex, render_run, resolve, Person, Site, Spec};

fn spec(text: &str) -> Spec {
    resolve(&[], &lex(text).unwrap(), &[]).unwrap()
}

const ONE: &str = "run python -c \"a b\"\non 1 sim\nfor 1h\nuse busybox:1\nname t\ndir /r/home/ada\n";

fn ada(shared: bool) -> Person {
    Person {
        user: "ada".to_string(),
        uid: 20001,
        gid: if shared { 30001 } else { 20001 },
        groups: vec![20001, 30001, 30003],
        home: Some("/r/home/ada".to_string()),
        shared,
    }
}

fn render(spec: &Spec, person: Option<Person>) -> String {
    render_run(spec, 7, "kluge", 0, &Site { root: Some("/r".to_string()), person, ..Site::default() })
}

fn env(yaml: &str, key: &str) -> Vec<String> {
    yaml.split(&format!("- name: {key}\n"))
        .skip(1)
        .map(|rest| rest.lines().next().unwrap().trim().trim_start_matches("value: ").trim_matches('"').to_string())
        .collect()
}

#[test]
fn the_pod_has_the_owners_ids_and_no_way_to_more() {
    for across in ["1", "2"] {
        let yaml = render(&spec(&format!("{ONE}across {across}\n")), Some(ada(false)));
        for line in [
            "runAsNonRoot: true",
            "runAsUser: 20001",
            "runAsGroup: 20001",
            "supplementalGroups: [20001, 30001, 30003]",
            "type: RuntimeDefault",
            "allowPrivilegeEscalation: false",
            "drop: [\"ALL\"]",
        ] {
            assert_eq!(yaml.matches(line).count(), 1, "{line}\n{yaml}");
        }
    }
    let shared = render(&spec(ONE), Some(ada(true)));
    assert!(shared.contains("runAsGroup: 30001"), "{shared}");
}

#[test]
fn every_command_starts_with_the_umask() {
    let command = |yaml: &str| -> Vec<String> {
        yaml.split("command:\n")
            .nth(1)
            .unwrap()
            .lines()
            .map_while(|line| line.trim_start().strip_prefix("- "))
            .map(|word| serde_json::from_str(word).unwrap_or_else(|_| word.to_string()))
            .collect()
    };
    let one = command(&render(&spec(ONE), Some(ada(false))));
    assert_eq!(one[..4], ["sh", "-c", "umask 077; exec \"$@\"", "kluge"]);
    assert_eq!(one[4], "python");
    assert_eq!(command(&render(&spec(ONE), Some(ada(true))))[2], "umask 027; exec \"$@\"");
    let mut script = spec(ONE);
    script.run = Vec::new();
    script.script = Some("srun hostname".to_string());
    script.across = 2;
    let script = command(&render(&script, Some(ada(false))));
    assert_eq!(script[3..], ["kluge", "bash", "--noprofile", "--norc", "/kluge/launch"]);
}

#[test]
fn the_pod_knows_its_home() {
    let yaml = render(&spec(ONE), Some(ada(false)));
    assert_eq!(env(&yaml, "HOME"), ["/r/home/ada"]);
    assert_eq!(env(&yaml, "USER"), ["ada"]);
    assert_eq!(env(&yaml, "LOGNAME"), ["ada"]);
    assert_eq!(env(&yaml, "KLUGE_RUN_DIR"), ["/r/home/ada/.kluge/7"]);
    // What the researcher set is kept, and is not set twice.
    let yaml = render(&spec(&format!("{ONE}with HOME=/tmp/x\n")), Some(ada(false)));
    assert_eq!(env(&yaml, "HOME"), ["/tmp/x"]);
}

#[test]
fn with_no_person_nothing_changes() {
    let yaml = render(&spec(ONE), None);
    for word in ["securityContext", "umask", "KLUGE_RUN_DIR\n", "- name: HOME"] {
        assert!(!yaml.replace("${KLUGE_RUN_DIR", "").contains(word), "{word}\n{yaml}");
    }
}
