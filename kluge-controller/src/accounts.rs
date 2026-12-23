//! The controller's own accounts. See docs/spec/identity.md.
//!
//! One Secret, one key for each user. A value is the SHA-256 of the user's
//! token, so reading the Secret does not let anyone in.
use super::{base64_decode, base64_encode, request, StoredRun};
use kluge_check::{Code, Diagnostic, Person, Spec};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;

/// The key that holds the gids. No user name starts like this.
const GROUPS: &str = "_groups";
const FIRST_UID: u32 = 20001;
const FIRST_GID: u32 = 30001;
/// The uid of a run that belongs to nobody.
const NOBODY: u32 = 65534;

const SECRET: &str = "/api/v1/namespaces/kluge/secrets/kluge-accounts";

/// What the Secret holds for one user.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Account {
    /// The hash of the token. Empty for a user who was removed.
    token: String,
    /// 0 until the controller has given one.
    uid: u32,
    groups: BTreeSet<String>,
    admin: bool,
    /// The Argon2id hash of the password, in PHC form. Empty when none.
    password: String,
}

/// The accounts by user name. The default lets nobody in.
#[derive(Default)]
pub struct Accounts {
    /// With the removed ones, whose uids are still taken.
    users: BTreeMap<String, Account>,
    /// The gid of each group, and of each set of groups that shares a run.
    /// A set's key is its names, sorted, with a space between.
    gids: BTreeMap<String, u32>,
    version: String,
}

/// Who a request is from.
#[derive(Clone, Default)]
pub struct Caller {
    pub user: String,
    pub groups: BTreeSet<String>,
    pub admin: bool,
    uid: u32,
    gids: Vec<u32>,
    /// There is no provider, so every run is this caller's.
    alone: bool,
}

impl Caller {
    pub(super) fn alone(user: &str) -> Self {
        Caller { user: user.to_string(), admin: true, alone: true, ..Caller::default() }
    }

    pub(super) fn is_alone(&self) -> bool {
        self.alone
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

    /// This caller's own ids, for files that are theirs alone.
    pub(super) fn person(&self, root: &str) -> Person {
        Person {
            user: self.user.clone(),
            uid: self.uid,
            gid: self.uid,
            groups: std::iter::once(self.uid).chain(self.gids.iter().copied()).collect(),
            home: Some(format!("{}/home/{}", root.trim_end_matches('/'), self.user)),
            shared: false,
        }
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
        let mut gids = BTreeMap::new();
        for (name, value) in secret["data"].as_object().into_iter().flatten() {
            let held = value.as_str().and_then(|text| base64_decode(text).ok()).unwrap_or_default();
            // One that cannot be read is an error. Passing over it would
            // give its id to someone else.
            let bad = |err: serde_json::Error| format!("{name}: {err}");
            if name == GROUPS {
                gids = serde_json::from_slice(&held).map_err(bad)?;
            } else {
                users.insert(name.clone(), serde_json::from_slice(&held).map_err(bad)?);
            }
        }
        let version = secret["metadata"]["resourceVersion"].as_str().unwrap_or("").to_string();
        Ok(Self { users, gids, version })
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
        // Without a uid, nothing can be done as them yet.
        self.users.iter().find(|(_, held)| held.token == hash && held.uid > 0).map(|(name, held)| self.caller_of(name, held))
    }

    fn caller_of(&self, name: &str, held: &Account) -> Caller {
        Caller {
            user: name.to_string(),
            groups: held.groups.clone(),
            admin: held.admin,
            uid: held.uid,
            gids: self
                .gids
                .iter()
                .filter(|(set, _)| set.split(' ').any(|group| held.groups.contains(group)))
                .map(|(_, gid)| *gid)
                .collect(),
            alone: false,
        }
    }

    /// The hash to check a login against. None for anyone who cannot log in.
    pub(super) fn password_of(&self, name: &str) -> Option<String> {
        self.users
            .get(name)
            .filter(|held| !held.token.is_empty() && held.uid > 0 && !held.password.is_empty())
            .map(|held| held.password.clone())
    }

    /// The caller a session is, while its user is there with the password
    /// it logged in with.
    pub(super) fn session_caller(&self, name: &str, password: &str) -> Option<Caller> {
        let held = self.users.get(name)?;
        (!held.token.is_empty() && held.uid > 0 && held.password == password).then(|| self.caller_of(name, held))
    }

    /// Read the accounts, and give an id to whoever has none.
    pub(super) fn settle(base: &str) -> Result<Self, String> {
        let mut accounts = Self::read(base)?;
        let mut changed = serde_json::Map::new();
        let mut next = accounts.users.values().map(|held| held.uid + 1).fold(FIRST_UID, u32::max);
        for (name, account) in accounts.users.iter_mut().filter(|(_, account)| account.uid == 0) {
            account.uid = next;
            next += 1;
            changed.insert(name.clone(), encoded(account)?);
        }
        let groups: BTreeSet<String> = accounts.users.values().flat_map(|held| held.groups.iter().cloned()).collect();
        if accounts.name_groups(groups) {
            changed.insert(GROUPS.to_string(), encoded(&accounts.gids)?);
        }
        if changed.is_empty() {
            return Ok(accounts);
        }
        accounts.save(base, changed)?;
        Self::read(base)
    }

    /// Give each of these a gid if it has none. True when one was given.
    fn name_groups(&mut self, sets: impl IntoIterator<Item = String>) -> bool {
        let had = self.gids.len();
        for set in sets {
            let next = self.gids.values().map(|gid| gid + 1).fold(FIRST_GID, u32::max);
            self.gids.entry(set).or_insert(next);
        }
        self.gids.len() > had
    }

    /// Write some keys, if nobody has written since these were read.
    fn save(&self, base: &str, data: serde_json::Map<String, serde_json::Value>) -> Result<(), String> {
        let patch = serde_json::json!({ "metadata": { "resourceVersion": self.version }, "data": data });
        request(base, "PATCH", SECRET, Some("application/merge-patch+json"), &patch.to_string()).map(|_| ())
    }

    /// The gid of the files of a run that names these groups.
    fn gid_for(&mut self, base: Option<&str>, groups: &[String]) -> Result<u32, String> {
        let set: BTreeSet<&str> = groups.iter().map(String::as_str).collect();
        let set = set.into_iter().collect::<Vec<_>>().join(" ");
        for _ in 0..5 {
            if let Some(gid) = self.gids.get(&set) {
                return Ok(*gid);
            }
            let base = base.ok_or("there is no cluster to keep the group's id in")?;
            *self = Self::settle(base)?;
            if self.name_groups([set.clone()]) {
                let data = [(GROUPS.to_string(), encoded(&self.gids)?)].into_iter().collect();
                let saved = self.save(base, data);
                // Read what is there now, whoever wrote it.
                *self = Self::read(base)?;
                match saved {
                    Err(why) if !why.starts_with("409") => return Err(why),
                    _ => {}
                }
            }
        }
        Err("kluge-accounts keeps changing. Try again".to_string())
    }

    /// Who a run is, inside its pod. `root` is the team root.
    pub(super) fn person(
        &mut self,
        base: Option<&str>,
        caller: Option<&Caller>,
        groups: &[String],
        root: &str,
    ) -> Result<Person, String> {
        let Some(caller) = caller else {
            return Ok(Person { user: "nobody".to_string(), uid: NOBODY, gid: NOBODY, ..Person::default() });
        };
        let mut person = caller.person(root);
        if !groups.is_empty() {
            person.gid = self.gid_for(base, groups)?;
            person.shared = true;
            // A set that was just named, or an admin outside the group.
            if !person.groups.contains(&person.gid) {
                person.groups.push(person.gid);
            }
        }
        Ok(person)
    }
}

pub(super) fn hash_of(token: &str) -> String {
    format!("{:x}", Sha256::digest(token.as_bytes()))
}

fn new_token() -> Result<String, String> {
    Ok(format!("kluge_{}", random_hex(32)?))
}

/// This many random bytes, in hex.
pub(super) fn random_hex(count: usize) -> Result<String, String> {
    let mut bytes = vec![0u8; count];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut bytes))
        .map_err(|err| err.to_string())?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn valid_user(name: &str) -> bool {
    name.len() <= 32
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// A value as a Secret holds it.
fn encoded(value: &impl serde::Serialize) -> Result<serde_json::Value, String> {
    let text = serde_json::to_vec(value).map_err(|err| err.to_string())?;
    Ok(serde_json::Value::String(base64_encode(&text)))
}

/// Set one user's account. No other user's is sent.
fn write(base: &str, held: &Accounts, name: &str, account: &Account) -> Result<(), String> {
    held.save(base, [(name.to_string(), encoded(account)?)].into_iter().collect())
        .map_err(|why| if why.starts_with("409") { "somebody else changed it just now. Try again\n".to_string() } else { why })
}

fn give_token(base: &str, held: &Accounts, name: &str, account: Account) -> Result<String, String> {
    let token = new_token()?;
    write(base, held, name, &Account { token: hash_of(&token), ..account })?;
    Ok(format!(
        "{token}\n\nThis is {name}'s token. It is not shown again. {name} runs `kluge login` and pastes it.\n"
    ))
}

const USAGE: &str = "kluge-controller user add NAME [--group GROUP]... [--admin]
kluge-controller user set NAME [--group GROUP]... [--admin]
kluge-controller user token NAME
kluge-controller user password NAME    reads the password from standard input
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
                return Ok(users
                    .iter()
                    .filter(|(_, account)| !account.token.is_empty())
                    .map(|(name, account)| list_line(name, account))
                    .collect());
            }
            ["password", name] => {
                let (code, out) = password_command(base, name, &mut std::io::stdin());
                return if code == 0 { Ok(out) } else { Err(out) };
            }
            ["add" | "set", name, rest @ ..] => (*name, options(rest)?),
            ["token" | "remove", name] => (*name, Account::default()),
            _ => return Err(USAGE.to_string()),
        };
        if !valid_user(name) {
            return Err(format!("{name} is not a user name. Use a-z, 0-9, and -, starting with a letter.\n"));
        }
        let held = Accounts::read(base)?;
        let had = held.users.get(name).cloned().unwrap_or_default();
        let known = Some(had.clone()).filter(|account| !account.token.is_empty());
        match (words[0], known) {
            ("add", Some(_)) => Err(format!(
                "{name} is already a user. For a new token: kluge-controller user token {name}\n"
            )),
            // Someone who was removed comes back to their own uid.
            ("add", None) => give_token(base, &held, name, Account { uid: had.uid, ..given }),
            ("token", Some(account)) => give_token(base, &held, name, account),
            ("set", Some(account)) => {
                let account = Account { token: account.token, uid: account.uid, password: account.password, ..given };
                write(base, &held, name, &account).map(|_| list_line(name, &account))
            }
            ("remove", Some(account)) => write(base, &held, name, &Account { uid: account.uid, ..Account::default() })
               .map(|_| format!("{name} is removed\n")),
            _ => Err(format!("{name} is not a user\n")),
        }
    };
    match answer() {
        Ok(out) => (0, out),
        Err(why) => (1, why),
    }
}


/// Whether this is the password the hash was made from.
pub(super) fn verify_password(password: &str, hash: &str) -> bool {
    use argon2::password_hash::{PasswordHash, PasswordVerifier};
    PasswordHash::new(hash).is_ok_and(|parsed| argon2::Argon2::default().verify_password(password.as_bytes(), &parsed).is_ok())
}

/// A hash to check against when there is none, so that a name that is not a
/// user takes as long to refuse as a wrong password.
pub(super) fn decoy_hash() -> &'static str {
    static DECOY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    DECOY.get_or_init(|| hash_password("not anybody's password").unwrap_or_default())
}

/// Argon2id, 19 MiB, 2 passes, 1 lane, a random salt. See
/// docs/spec/identity.md "Passwords and sessions".
fn hash_password(password: &str) -> Result<String, String> {
    use argon2::password_hash::{PasswordHasher, SaltString};
    let mut salt = [0u8; 16];
    std::fs::File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut salt)).map_err(|err| err.to_string())?;
    let salt = SaltString::encode_b64(&salt).map_err(|err| err.to_string())?;
    let params = argon2::Params::new(19 * 1024, 2, 1, None).map_err(|err| err.to_string())?;
    argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|err| err.to_string())
}

/// `kluge-controller user password NAME`: one line of `input` becomes the
/// password of a user who exists.
pub fn password_command(base: &str, name: &str, input: &mut dyn Read) -> (i32, String) {
    let mut answer = || -> Result<String, String> {
        let mut raw = Vec::new();
        input.take(4096).read_to_end(&mut raw).map_err(|err| err.to_string())?;
        let text = String::from_utf8(raw).map_err(|_| "the password is not UTF-8\n".to_string())?;
        let line = text.split('\n').next().unwrap_or("");
        let password = line.strip_suffix('\r').unwrap_or(line);
        if !(12..=128).contains(&password.chars().count()) {
            return Err("a password has 12 to 128 characters\n".to_string());
        }
        let held = Accounts::read(base)?;
        let Some(account) = held.users.get(name).filter(|account| !account.token.is_empty()).cloned() else {
            return Err(format!("{name} is not a user\n"));
        };
        write(base, &held, name, &Account { password: hash_password(password)?, ..account })?;
        Ok(format!("{name}'s password is set\n"))
    };
    match answer() {
        Ok(out) => (0, out),
        Err(why) => (1, why),
    }
}
