# Identity

Who is calling, what they may do, and who may read what a run leaves behind. Decided by the owner on 2026-12-15: accounts are local to the controller for now, a run is private to its owner or shared with groups named on that run, and AD/LDAP, Google, and GitHub come later.

## The shape

Two questions are kept apart, so that a later provider answers only the first.

1. **A provider** says who someone is: a user name and their groups. The first provider is the controller's own list. LDAP, Google, and GitHub are others.
2. **Kluge** gives that person a token, and from then on looks only at the token. Runs, permissions, and the CLI do not know which provider was asked.

## Accounts

With `auth.provider: local` the controller keeps the accounts in one Secret in its namespace, `kluge-accounts`, with one key for each user. A value holds the SHA-256 of that user's token. The token itself is shown once and is not stored.

A token is 32 random bytes, so it cannot be guessed and needs no lockout, no strength rule, and no reset by mail. A lost token is replaced. A token is how the CLI signs in. A person in the workbench signs in with a password: see "Passwords and sessions".

An admin is someone who can `kubectl exec` into the controller. There is no way to make a user over the API. An account marked as admin sees and cancels every run, and cannot make users:

```text
kubectl -n kluge exec deploy/kluge-controller -c controller -- kluge-controller user add ada
kluge-controller user token ada     a new token. The old one stops working
kluge-controller user remove ada    the token stops working. Their runs are not touched
kluge-controller user list
```

A user name matches `^[a-z][a-z0-9-]{0,31}$`. Adding a user who exists is an error, so it cannot replace a token by accident. The controller reads the Secret on each poll, so a change holds within a few seconds. If a read fails it keeps the last list. Before the first read nobody is let in.

## The token

A request carries `Authorization: Bearer <token>`. With a provider set, every path of the API needs one, the storage paths included. The exception is `POST /admit` on the webhook's port, which the API server calls. A request with no token, or one that is not known, is answered 401 with `auth.identity` and the words `run kluge login`. `GET /whoami` says who it is.

`auth.provider: ""` is the API as it was: anyone who can reach it is the one caller. The chart's default is `local`.

`kluge login` is an exact word, like `menu`. It reads the token from standard input, without echo at a terminal, asks the API who it is, and writes it to `~/.kluge/token` with mode 600. It writes nothing when the API refuses it. `KLUGE_TOKEN` comes before the file. The token is never an argument, where `ps` and the shell's history would show it.

The API is plain HTTP. `kubectl port-forward` and a private network protect the token on the way. Anything more open needs TLS in front first.

## Passwords and sessions

Decided by the owner on 2026-12-18. The workbench, in a browser or on the Mac, signs in with a user name and a password. An admin always has a password and signs in here, whatever provider comes later. Other users move to single sign-on when E27-T4 brings it. The CLI keeps its token.

```text
kluge-controller user password ada     reads the new password from standard input
```

- A password has 12 to 128 characters. `user password` reads one line and takes the line ending off. It sets a password for a user who exists and for nobody else.
- The account keeps an Argon2id hash of it, in PHC form, with a random salt, 19 MiB of memory, 2 passes, and 1 lane. The password itself is not kept, logged, or shown. `user remove` takes the hash away with the token. `user token` leaves it.
- `POST /login` takes `{"user":"ada","password":"..."}`. It is the one path, with `/admit`, that needs no token. A right pair is answered 200 with the body of `GET /whoami` and a cookie: `Set-Cookie: kluge_session=<64 hex>; HttpOnly; SameSite=Strict; Path=/; Max-Age=43200`. A wrong user and a wrong password get the same answer, 401 `auth.login: wrong user or password`.
- After 5 wrong passwords for one user name in 15 minutes, that name is answered 429 `auth.login: too many tries, wait 15 minutes` for 15 minutes, with the right password too. The count is kept in memory.
- The controller keeps a session in memory, as the SHA-256 of its id, for 12 hours from login. A restart of the controller ends every session. A session of a user who was removed, or whose password was changed, ends at its next request.
- A request with the cookie is that user, as one with their token is. When a request has both, the token decides.
- A request let in by the cookie that changes anything, any `POST`, `PUT`, or `DELETE`, must also carry the header `X-Kluge: 1`. Without it the answer is 403 `auth.session: send X-Kluge: 1`. A page on another port of the same host is the same site to a browser, so `SameSite` does not stop it sending the cookie. It cannot add that header without asking first, and the API answers no such question.
- `POST /logout` ends the caller's session and answers 200 with the cookie cleared.

The API is still plain HTTP, so a password crosses the network as a token does. The same rule holds: a port-forward or a private network, and TLS in front of anything more open.

## Runs

Decided by the owner on 2026-12-15: to anyone who may not read it, a run is its stats only. An admin sees everything.

- A run has an owner, the caller who submitted it. Its record keeps the owner and the groups, so a restart does not change who may read it. A `Run` made with `kubectl apply`, and a Job that Kluge did not number, belong to nobody: only an admin can read or cancel them.
- **Who may read a run:** its owner, a member of one of its groups, and an admin. That covers its name, owner, explain line, logs, attach target, and outputs.
- **Who may cancel it:** its owner and an admin. Someone who can read it and not cancel it is answered 403.
- **Anyone else** gets its row in `GET /runs` with the number, state, GPUs, machines, age, and wall time, so that a full pool can be explained. The name, owner, and explain line are empty strings. Every other path answers 404, the same as for a run that does not exist.
- `group vision nlp` on a run shares it with those groups. The phrase's letter is `g`. With no `group`, the run is private. `group` with nothing after it makes one run private when the `Klugefile` shares them all. The caller must be in each group named, or be an admin, or the run is refused with `auth.group`.
- With a provider set, `team` must be one of the caller's groups, or the caller an admin. Otherwise it is `auth.team`. `team.names` still holds as well.
- A name means the caller's own runs first. `kluge logs train` is the caller's latest `train`, and only when they have none, the latest `train` they can read. `also` in the answer to a submit lists only the caller's own runs.
- A row has `mine`, true for the caller's own runs. `kluge load` and the load window count those as mine. A run with no name to show is `-` in `kluge status` and `private` in the window.

A user's groups, and whether they are an admin, are set with the account:

```text
kluge-controller user add ada --group vision --group nlp
kluge-controller user add root-ada --admin
kluge-controller user set ada --group vision     replaces the groups and the admin mark
kluge-controller user list                       each user, `admin`, and the groups
```

A group is made by naming it, and its name has the form of a user name. A new token does not change them. `GET /whoami` returns `user`, `groups`, and `admin`. With no provider the one caller is an admin.

## Files

Every run mounts the team root, so who may read a file is the filesystem's rule. The API asks the same filesystem and has no list of its own. This section holds when a provider is set.

**Ids.** Each user has a uid, from 20001 up, and a group of their own with the same number. Each group has a gid, from 30001 up. The controller gives them on its next poll and keeps them in `kluge-accounts`. An id is never given twice: a removed user keeps their uid, so nobody new can own their files, and adding the same name again gives it back. Two or more groups named on one run get a gid of their own, because a file has one group. A member of any of them carries it. NFS without Kerberos sends at most 16 groups, so a user in more than that may be refused by such a server.

**The pod.**

- It runs as its owner's uid and not as root, with no capabilities, no way to gain any, and the runtime's default seccomp profile. An image that only works as root does not work. Slurm has the same rule.
- Its group is the owner's own, or the gid of the run's groups when it names some. It also carries every gid the owner is entitled to.
- Its umask is 077, or 027 for a run with groups. A container has no setting for that, so the command is started by `sh -c 'umask 077; exec "$@"'`, a one-line `run` included. The image needs `sh`.
- `HOME`, `USER`, and `LOGNAME` are the owner's, unless `with` sets them.
- The files that `srun` and the waiting pods meet over are in `{home}/.kluge/{number}`, which only the owner can write. They are run as commands, so they cannot be in a shared `dir`.
- A run that belongs to nobody has uid 65534 and no home.

**Home.** `{team.root}/home/<user>` is made the first time the user submits a run or writes a file. It belongs to the user with mode 711: others can pass through to something shared inside it and cannot list it. A run with no `dir` works in its owner's home.

**`into`.** It is made when it does not exist, for the owner alone. For a run with groups it is readable by the run's gid, and what is made in it takes that group. The directories above it that the owner owns are opened to passing through, and not to listing.

**Checks.** The caller can read `dir`, and can write `into` or the place it would be made. Otherwise the code is `path.denied`.

**The controller.** It runs as root with five capabilities: `CHOWN`, `DAC_OVERRIDE`, and `FOWNER` to make homes, and `SETUID` and `SETGID` to act as a caller. Whatever it does with a user's path, listing, reading, writing, or making `into`, it does with that user's uid and groups set on the thread, so the kernel and the file server decide. It never does it as root, where a link swapped in at the right moment would lead it to somebody else's file. An admin reads as root and writes as themselves. A file written through the API is readable by its owner alone, or by the group when its directory was shared.

**The team root.** A user who can write the team root could rename `home`. When others can write it, the controller sets its sticky bit, as `/tmp` has. `home` and `.kluge-cache` belong to root, and `.kluge-cache` is closed to everyone else. A server that maps root to nobody cannot be used this way, and the controller says so when it starts.

**What this does not cover.** A file server that believes whatever uid a client states must not be reachable from a pod. An NFS export has to refuse clients on ports above 1023, the `secure` option, because a run cannot use a lower one. Files made before accounts were turned on keep the modes they had.

## Providers that come later

Each of these replaces the local list, and gives the same Kluge token at the end.

| Provider | How a person proves who they are | Groups from | What it needs |
| --- | --- | --- | --- |
| LDAP and AD | `kluge login` asks for a user name and password. The controller binds to the directory as that person and does not keep the password | `memberOf` | TLS to the directory, and TLS on the Kluge API, because a password crosses it. Gives real uids and gids |
| GitHub | `kluge login` shows a code to enter in a browser, the device flow | The teams of one organisation | An OAuth app. The controller needs the internet |
| Google | The same device flow | Google Workspace groups, through the directory API | An OAuth client, a Workspace admin's grant to read groups, and the domain to accept. A plain Google account has no groups |

Tokens from these providers expire, so that someone who leaves the directory loses access. Local tokens end when an admin removes them.
