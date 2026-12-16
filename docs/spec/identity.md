# Identity

Who is calling, what they may do, and who may read what a run leaves behind. Decided by the owner on 2026-12-15: accounts are local to the controller for now, a run is private to its owner or shared with groups named on that run, and AD/LDAP, Google, and GitHub come later.

## The shape

Two questions are kept apart, so that a later provider answers only the first.

1. **A provider** says who someone is: a user name and their groups. The first provider is the controller's own list. LDAP, Google, and GitHub are others.
2. **Kluge** gives that person a token, and from then on looks only at the token. Runs, permissions, and the CLI do not know which provider was asked.

## Accounts

With `auth.provider: local` the controller keeps the accounts in one Secret in its namespace, `kluge-accounts`, with one key for each user. A value holds the SHA-256 of that user's token. The token itself is shown once and is not stored.

There are no passwords. A token is 32 random bytes, so it cannot be guessed and needs no lockout, no strength rule, and no reset by mail. A lost token is replaced.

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

Not built. E27-T3.

The API's checks do not hold inside a pod. Every run mounts the team root, so until this is built any run can read and write any other run's files. Privacy has to be the filesystem's:

- Each user has a uid and each group a gid, given by the controller, or by LDAP when that is the provider. A pod runs as its owner's uid, and not as root.
- A private run's files are readable by that uid alone. A shared run's files belong to a gid for its groups. Two or more groups on one run get a gid of their own, which the members of each of them carry, because a file has one group.
- An image that only works as root does not work under this rule. Slurm has the same rule.

## Providers that come later

Each of these replaces the local list, and gives the same Kluge token at the end.

| Provider | How a person proves who they are | Groups from | What it needs |
| --- | --- | --- | --- |
| LDAP and AD | `kluge login` asks for a user name and password. The controller binds to the directory as that person and does not keep the password | `memberOf` | TLS to the directory, and TLS on the Kluge API, because a password crosses it. Gives real uids and gids |
| GitHub | `kluge login` shows a code to enter in a browser, the device flow | The teams of one organisation | An OAuth app. The controller needs the internet |
| Google | The same device flow | Google Workspace groups, through the directory API | An OAuth client, a Workspace admin's grant to read groups, and the domain to accept. A plain Google account has no groups |

Tokens from these providers expire, so that someone who leaves the directory loses access. Local tokens end when an admin removes them.
