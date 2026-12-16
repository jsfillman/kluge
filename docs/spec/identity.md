# Identity

Who is calling, what they may do, and who may read what a run leaves behind. Decided by the owner on 2026-12-15: accounts are local to the controller for now, a run is private to its owner or shared with groups named on that run, and AD/LDAP, Google, and GitHub come later.

## The shape

Two questions are kept apart, so that a later provider answers only the first.

1. **A provider** says who someone is: a user name and their groups. The first provider is the controller's own list. LDAP, Google, and GitHub are others.
2. **Kluge** gives that person a token, and from then on looks only at the token. Runs, permissions, and the CLI do not know which provider was asked.

## Accounts

With `auth.provider: local` the controller keeps the accounts in one Secret in its namespace, `kluge-accounts`, with one key for each user. A value holds the SHA-256 of that user's token. The token itself is shown once and is not stored.

There are no passwords. A token is 32 random bytes, so it cannot be guessed and needs no lockout, no strength rule, and no reset by mail. A lost token is replaced.

An admin is someone who can `kubectl exec` into the controller. There is no admin account, and no way to make a user over the API:

```text
kubectl -n kluge exec deploy/kluge-controller -c controller -- kluge-controller user add ada
kluge-controller user token ada     a new token. The old one stops working
kluge-controller user remove ada    the token stops working. Their runs are not touched
kluge-controller user list
```

A user name matches `^[a-z][a-z0-9-]{0,31}$`. Adding a user who exists is an error, so it cannot replace a token by accident. The controller reads the Secret on each poll, so a change holds within a few seconds. If a read fails it keeps the last list. Before the first read nobody is let in.

## The token

A request carries `Authorization: Bearer <token>`. With a provider set, every path of the API needs one, the storage paths included. The exception is `POST /admit` on the webhook's port, which the API server calls. A request with no token, or one that is not known, is answered 401 with `auth.identity` and the words `run kluge login`. `GET /whoami` returns `{"user":"<name>"}`.

`auth.provider: ""` is the API as it was: anyone who can reach it is the one caller. The chart's default is `local`.

`kluge login` is an exact word, like `menu`. It reads the token from standard input, without echo at a terminal, asks the API who it is, and writes it to `~/.kluge/token` with mode 600. It writes nothing when the API refuses it. `KLUGE_TOKEN` comes before the file. The token is never an argument, where `ps` and the shell's history would show it.

The API is plain HTTP. `kubectl port-forward` and a private network protect the token on the way. Anything more open needs TLS in front first.

## Runs

Not built. E27-T2.

- A run has an owner, the caller who submitted it. A `Run` made with `kubectl apply` belongs to nobody, and only an admin can cancel it.
- Only the owner cancels a run.
- `group vision nlp` on a run shares it with those groups. The phrase's letter is `g`. With no `group`, the run is private. The owner must be in each group named.
- The owner, and the members of the run's groups, can read its logs, its explain line, its outputs, and its files. To anyone else it is a row with its owner, state, and GPUs, so that a full pool can be explained. Its name is not shown.
- `team` is checked against the groups of the caller.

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
