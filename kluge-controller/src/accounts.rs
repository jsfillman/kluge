//! The controller's own accounts. See docs/spec/identity.md.
//!
//! One Secret, one key for each user. A value is the SHA-256 of the user's
//! token, so reading the Secret does not let anyone in.
use super::{base64_decode, base64_encode, request, StoredRun};
use kluge_check::{Code, Diagnostic, Spec};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;

const SECRET: &str = "/api/v1/namespaces/kluge/secrets/kluge-accounts";

/// What the Secret holds for one user.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Account {
    /// The hash of the token.
    token: String,
    groups: BTreeSet<String>,
    admin: bool,
}

/// The accounts by user name. The default lets nobody in.
#[derive(Default)]
pub struct Accounts {
    users: BTreeMap<String, Account>,
}

/// Who a request is from.
#[derive(Clone, Default)]
pub struct Caller {
    pub user: String,
    pub groups: BTreeSet<String>,
    pub admin: bool,
    /// There is no provider, so every run is this caller's.
    alone: bool,
}

impl Caller {
    pub(super) fn alone(user: &str) -> Self {
        Caller { user: user.to_string(), admin: true, alone: true, ..Caller::default() }
    }

    /// The owner to keep with a run. Nobody's, when nobody was asked.
    pub(super) fn owner(&self) -> &str {
        if self.alone { "" } else { &self.user }
    }

    pub(super) fn owns(&self, run: &StoredRun) -> bool {
        self.alone || (!run.owner.is_empty() && run.owner == self.user)
    }

    pub(super) fn reads(&self, run: &StoredRun) -> bool {
        self.admin || self.owns(run) || run.groups.iter().any(|group| self.groups.contains(group))
    }

    pub(super) fn describe(&self) -> serde_json::Value {
        serde_json::json!({ "user": self.user, "groups": self.groups, "admin": self.admin })
    }

    /// Whether this caller may charge the team and share with the groups.
    pub(super) fn check(&self, spec: &Spec) -> Vec<Diagnostic> {
        if self.admin {
            return Vec::new();
        }
        let team = spec
            .team
            .iter()
            .filter(|team| !self.groups.contains(*team))
            .map(|team| kluge_check::refusal_of(Code::AuthTeam, "caller cannot charge this team", team));
        let groups = spec
            .group
            .iter()
            .filter(|group| !self.groups.contains(*group))
            .map(|group| kluge_check::refusal_of(Code::AuthGroup, "caller is not in this group", group));
        team.chain(groups).collect()
    }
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
                .and_then(|bytes| serde_json::from_slice::<Account>(&bytes).ok());
            if let Some(account) = held.filter(|account| !account.token.is_empty()) {
                users.insert(name.clone(), account);
            }
        }
        Ok(Self { users })
    }

    /// The user a request's head names, by its bearer token.
    pub(super) fn caller(&self, head: &str) -> Option<Caller> {
        let token = head.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            if !name.eq_ignore_ascii_case("authorization") {
                return None;
            }
            value.trim().strip_prefix("Bearer ")
        })?;
        let hash = hash_of(token.trim());
        self.users.iter().find(|(_, held)| held.token == hash).map(|(name, held)| Caller {
            user: name.clone(),
            groups: held.groups.clone(),
            admin: held.admin,
            alone: false,
        })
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

/// Set one user's account, or remove it. No other user's is sent.
fn write(base: &str, name: &str, account: Option<&Account>) -> Result<(), String> {
    let value = match account {
        Some(account) => Some(base64_encode(&serde_json::to_vec(account).map_err(|err| err.to_string())?)),
        None => None,
    };
    let patch = serde_json::json!({ "data": { name: value } }).to_string();
    request(base, "PATCH", SECRET, Some("application/merge-patch+json"), &patch).map(|_| ())
}

fn give_token(base: &str, name: &str, account: Account) -> Result<String, String> {
    let token = new_token()?;
    write(base, name, Some(&Account { token: hash_of(&token), ..account }))?;
    Ok(format!(
        "{token}\n\nThis is {name}'s token. It is not shown again. {name} runs `kluge login` and pastes it.\n"
    ))
}

const USAGE: &str = "kluge-controller user add NAME [--group GROUP]... [--admin]
kluge-controller user set NAME [--group GROUP]... [--admin]
kluge-controller user token NAME
kluge-controller user remove NAME
kluge-controller user list
";

/// The groups and the admin mark that the options name.
fn options(words: &[&str]) -> Result<Account, String> {
    let mut account = Account::default();
    let mut words = words.iter();
    while let Some(word) = words.next() {
        match *word {
            "--admin" => account.admin = true,
            "--group" => {
                let group = words.next().ok_or(USAGE)?;
                if !valid_user(group) {
                    return Err(format!("{group} is not a group name. Use a-z, 0-9, and -, starting with a letter.\n"));
                }
                account.groups.insert(group.to_string());
            }
            _ => return Err(USAGE.to_string()),
        }
    }
    Ok(account)
}

fn list_line(name: &str, account: &Account) -> String {
    let mut line = name.to_string();
    for word in account.admin.then_some("admin").into_iter().chain(account.groups.iter().map(String::as_str)) {
        line.push(' ');
        line.push_str(word);
    }
    line.push('\n');
    line
}

/// `kluge-controller user ...`, run by an admin inside the controller's pod.
pub fn user_command(base: &str, args: &[String]) -> (i32, String) {
    let answer = || -> Result<String, String> {
        let words: Vec<&str> = args.iter().map(String::as_str).collect();
        let (name, given) = match words.as_slice() {
            ["list"] => {
                let users = Accounts::read(base)?.users;
                return Ok(users.iter().map(|(name, account)| list_line(name, account)).collect());
            }
            ["add" | "set", name, rest @ ..] => (*name, options(rest)?),
            ["token" | "remove", name] => (*name, Account::default()),
            _ => return Err(USAGE.to_string()),
        };
        if !valid_user(name) {
            return Err(format!("{name} is not a user name. Use a-z, 0-9, and -, starting with a letter.\n"));
        }
        let known = Accounts::read(base)?.users.remove(name);
        match (words[0], known) {
            ("add", Some(_)) => Err(format!(
                "{name} is already a user. For a new token: kluge-controller user token {name}\n"
            )),
            ("add", None) => give_token(base, name, given),
            ("token", Some(account)) => give_token(base, name, account),
            ("set", Some(account)) => {
                let account = Account { token: account.token, ..given };
                write(base, name, Some(&account)).map(|_| list_line(name, &account))
            }
            ("remove", Some(_)) => write(base, name, None).map(|_| format!("{name} is removed\n")),
            _ => Err(format!("{name} is not a user\n")),
        }
    };
    match answer() {
        Ok(out) => (0, out),
        Err(why) => (1, why),
    }
}
