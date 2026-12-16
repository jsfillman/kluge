//! The controller's own accounts. See docs/spec/identity.md.
//!
//! One Secret, one key for each user. A value is the SHA-256 of the user's
//! token, so reading the Secret does not let anyone in.
use super::{base64_decode, base64_encode, request};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Read;

const SECRET: &str = "/api/v1/namespaces/kluge/secrets/kluge-accounts";

/// User names, each with the hash of its token. The default lets nobody in.
#[derive(Default)]
pub struct Accounts {
    users: BTreeMap<String, String>,
}

impl Accounts {
    pub fn read(base: &str) -> Result<Self, String> {
        let body = request(base, "GET", SECRET, None, "")?;
        let secret: serde_json::Value = serde_json::from_str(&body).map_err(|err| err.to_string())?;
        if secret["kind"] != "Secret" {
            return Err("the answer is not a Secret".to_string());
        }
        let mut users = BTreeMap::new();
        for (name, value) in secret["data"].as_object().into_iter().flatten() {
            let held = value
                .as_str()
                .and_then(|text| base64_decode(text).ok())
                .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
            if let Some(hash) = held.as_ref().and_then(|held| held["token"].as_str()) {
                users.insert(name.clone(), hash.to_string());
            }
        }
        Ok(Self { users })
    }

    /// The user a request's head names, by its bearer token.
    pub(super) fn caller(&self, head: &str) -> Option<&str> {
        let token = head.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            if !name.eq_ignore_ascii_case("authorization") {
                return None;
            }
            value.trim().strip_prefix("Bearer ")
        })?;
        let hash = hash_of(token.trim());
        self.users.iter().find(|(_, held)| **held == hash).map(|(name, _)| name.as_str())
    }
}

fn hash_of(token: &str) -> String {
    format!("{:x}", Sha256::digest(token.as_bytes()))
}

fn new_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut bytes))
        .map_err(|err| err.to_string())?;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!("kluge_{hex}"))
}

fn valid_user(name: &str) -> bool {
    name.len() <= 32
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Set one user's value, or remove it. No other user's is sent.
fn write(base: &str, name: &str, value: Option<String>) -> Result<(), String> {
    let patch = serde_json::json!({ "data": { name: value } }).to_string();
    request(base, "PATCH", SECRET, Some("application/merge-patch+json"), &patch).map(|_| ())
}

fn give_token(base: &str, name: &str) -> Result<String, String> {
    let token = new_token()?;
    let held = serde_json::json!({ "token": hash_of(&token) }).to_string();
    write(base, name, Some(base64_encode(held.as_bytes())))?;
    Ok(format!(
        "{token}\n\nThis is {name}'s token. It is not shown again. {name} runs `kluge login` and pastes it.\n"
    ))
}

const USAGE: &str = "kluge-controller user add NAME | token NAME | remove NAME | list\n";

/// `kluge-controller user ...`, run by an admin inside the controller's pod.
pub fn user_command(base: &str, args: &[String]) -> (i32, String) {
    let answer = || -> Result<String, String> {
        let words: Vec<&str> = args.iter().map(String::as_str).collect();
        let name = match words.as_slice() {
            ["list"] => {
                return Ok(Accounts::read(base)?.users.keys().map(|name| format!("{name}\n")).collect());
            }
            ["add" | "token" | "remove", name] => *name,
            _ => return Err(USAGE.to_string()),
        };
        if !valid_user(name) {
            return Err(format!("{name} is not a user name. Use a-z, 0-9, and -, starting with a letter.\n"));
        }
        let known = Accounts::read(base)?.users.contains_key(name);
        match (words[0], known) {
            ("add", true) => Err(format!(
                "{name} is already a user. For a new token: kluge-controller user token {name}\n"
            )),
            ("add", false) | ("token", true) => give_token(base, name),
            ("remove", true) => write(base, name, None).map(|_| format!("{name} is removed\n")),
            _ => Err(format!("{name} is not a user\n")),
        }
    };
    match answer() {
        Ok(out) => (0, out),
        Err(why) => (1, why),
    }
}
