use kluge_check::{Code, Diagnostic, Severity, Span};
use kluge_cli::{execute, CheckClient};

struct Api {
    names: Vec<String>,
}

impl CheckClient for Api {
    fn check(&self, _: &kluge_check::Spec) -> Result<Vec<kluge_check::Diagnostic>, String> {
        Ok(Vec::new())
    }
    fn list(&self) -> Result<Vec<String>, String> {
        Ok(self.names.clone())
    }
    fn explain(&self, name: &str) -> Result<Diagnostic, String> {
        if !self.names.iter().any(|item| item == name || item.starts_with(name)) {
            return Err(format!("unknown run {name}"));
        }
        Ok(Diagnostic {
            code: Code::PoolWaiting,
            severity: Severity::Note,
            message: "waiting for a machine".to_string(),
            span: Span {
                file: String::new(),
                line: 1,
                column: 1,
                text: name.to_string(),
                label: None,
            },
            notes: Vec::new(),
            suggestions: Vec::new(),
        })
    }
}

fn args(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_string()).collect()
}

#[test]
fn status_prints_the_columns() {
    let api = Api {
        names: vec!["ablation".to_string(), "other".to_string()],
    };
    let (code, out) = execute(&args(&["kluge", "status"]), &api);
    assert_eq!(code, 0, "{out}");
    let header = out.lines().next().unwrap_or("");
    assert!(header.contains("NAME"), "{out}");
    assert!(header.contains("STATE"), "{out}");
    assert!(header.contains("GPUS"), "{out}");
    assert!(header.contains("AGE"), "{out}");
    assert!(out.contains("ablation") && out.contains("other"), "{out}");
}

#[test]
fn status_one_row_includes_the_explain_line() {
    let api = Api {
        names: vec!["ablation".to_string(), "other".to_string()],
    };
    let (code, out) = execute(&args(&["kluge", "status", "ab"]), &api);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("ablation"), "{out}");
    assert!(!out.contains("other"), "{out}");
    assert!(out.contains("waiting for a machine"), "{out}");
}

#[test]
fn status_prefix_errors() {
    let api = Api {
        names: vec!["ablation".to_string(), "absolute".to_string()],
    };
    let (code, out) = execute(&args(&["kluge", "status", "ab"]), &api);
    assert_ne!(code, 0);
    assert!(out.contains("parse.ambiguous"), "{out}");
    let (code, out) = execute(&args(&["kluge", "status", "missing"]), &api);
    assert_ne!(code, 0);
    assert!(out.contains("unknown run"), "{out}");
}
