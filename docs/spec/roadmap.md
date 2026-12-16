# Roadmap

The order is the product order. A later phase does not start by mocking a UI over commands that do not exist.

## First build

A researcher can submit, watch logs, and cancel, on a reserved pool, with checks that refuse a bad sentence.

- Helm chart, namespace, taint documentation, Kueue queue, `Run` CRD, controller, webhook.
- Parser for the sentence, `*.kluge`, `Klugefile`, and the `#SBATCH` subset in [language](language.md).
- Verbs `run`, `status`, `logs`, `cancel`.
- Prefix abbreviations, whole-word synonyms, and `kluge completion install`.
- Local checks, server checks, the diagnostic format, and `--fix` from [checks](checks.md).
- `--dry-run` and `--json`.
- Ctrl-C detaches the log stream and leaves the Job running.
- One shared filesystem path, configured by the admin. The laptop is not the source of the code yet.
- Acceptance: one GPU from a laptop, then eight GPUs on the reserved nodes, including one `#SBATCH` file and one file that `--fix` rewrites.

## Second build

The same API, with the rest of the daily verbs.

- `watch` TUI. `q` detaches.
- `explain` renders the waiting note or the terminal reason in the same diagnostic style.
- `debug` and `attach`.
- Pending text comes from Kueue and the Pod: quota, gang, image pull, or the pool being full.

## Third build

Declared output sync and the menu-bar app. The menu is specified in [language](language.md), the shell in [desktop](desktop.md). They do not make Slurm look obsolete. The core is the sentence in [language](language.md) and the refusal in [checks](checks.md), typed at a real `kluge` binary. The app is built after the live path below, so its first screenshot shows a live run.

## The live build

Everything through E22 was proven on a machine with no cluster and no display: pure functions, recorded requests, and a chart that renders. As of December 2026 there is a Mac whose Docker Desktop runs a three-node Kubernetes. This is the order from here.

1. **E23, the local cluster.** Docker Desktop's Kubernetes, prepared with a tainted pool of simulated GPUs, and a controller image. See [local](local.md).
2. **E24, the live path.** What a real API server requires of the controller and the chart: a client that reads a real response, a way to reach the API server, permissions, the team volume, a webhook the API server can call, a queue that admits, and run state, logs, and cancel read from live objects. See [cluster](cluster.md) "The controller and the API server". It ends with the first-build acceptance transcript on the local cluster.
3. **E25, the binary by itself.** Flags that work with no address, and `--fix` that asks the pool instead of assuming one.
4. **E26, the Mac app.** The bundle, a menu and a load view that read the live API, the load window drawn with ST-UI, then the two screenshots that close E10-T3 and E22-T3.
5. **E19-T7, the mount.** macFUSE over the cache, read-only.

The local cluster's GPUs are simulated. E8-T3 stays `blocked-on-cluster` until a node with a real GPU.

## Tickets for the rest

The board's later epics are the plan for this document. E17 is the rest of the first build. E18 is the second build. E19 is [storage](storage.md). E20 is the list below. E21 is [queue](queue.md): the small-job reserve, temporary project priority, and the evidence check. E22 is the load view in that same document. E23 through E26 are the live build above.

## Later, only with a reason

- Borrowing idle nodes from Slinky above a configured floor, giving them back when Slurm has pending work, never preempting a running Slurm job.
- A run record that can refuse to treat a machine failure as a result. The first build's `Run` is the place that record would attach.
- Arrays and job dependencies in the `#SBATCH` reader.
- An agent-facing API beyond `--json` on the commands, once the commands have stopped changing.
- AD/LDAP, GitHub, and Google as [identity](identity.md) providers, TLS on the Kluge API, and a TLS client in the controller in place of the proxy sidecar.
- A File Provider extension in place of macFUSE, and a writable mount.
