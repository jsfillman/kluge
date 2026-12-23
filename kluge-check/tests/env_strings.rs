use kluge_check::{lex, render_workload, resolve};

fn yaml(extra: &str) -> String {
    let text = format!("run train.py\non 1 h100\nfor 1h\nname demo\nuse busybox\ndir /scratch/team\n{extra}");
    render_workload(&resolve(&[], &lex(&text).unwrap(), &[]).unwrap())
}

fn values(yaml: &str) -> Vec<&str> {
    let env = yaml.split("env:\n").nth(1).unwrap().split("resources:").next().unwrap();
    env.lines()
        .filter_map(|line| line.trim_start().strip_prefix("value: "))
        .collect()
}

#[test]
fn every_env_value_is_quoted() {
    for text in [yaml(""), yaml("across 2\n")] {
        let found = values(&text);
        assert!(found.len() > 10, "{text}");
        for value in found {
            assert!(value.starts_with('"') && value.ends_with('"') && value.len() >= 2, "{value}");
        }
    }
}

#[test]
fn a_number_is_a_string() {
    let text = yaml("");
    assert!(text.contains("- name: RANK\n          value: \"0\"\n"), "{text}");
    assert!(text.contains("- name: MASTER_PORT\n          value: \"29500\"\n"), "{text}");
}

#[test]
fn a_quote_and_a_backslash_are_escaped() {
    let text = "run train.py\non 1 h100\nfor 1h\nname demo\nuse busybox\ndir /scratch/team\n";
    let mut spec = resolve(&[], &lex(text).unwrap(), &[]).unwrap();
    spec.with.push(("GREETING".to_string(), r#"say \"hi" c:\tmp"#.to_string()));
    let text = render_workload(&spec);
    assert!(text.contains(r#"value: "say \\\"hi\" c:\\tmp""#), "{text}");
}
