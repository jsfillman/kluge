# Decisions

A record of what this design is, and of the earlier shapes that were dropped. Dates below are the conversation, not release dates.

## What Kluge is

Kluge is the front door to GPU work on a Kubernetes cluster the systems team already runs. A researcher types a sentence. A controller turns the sentence into an ordinary Job and admits it through a queue. The reserved GPU nodes are tainted so only that controller's service account can schedule there.

Slinky, or any other Slurm-on-Kubernetes install, can keep the rest of the cluster. Kluge does not replace `slurmctld`, and it does not borrow Slurm's nodes in the first build. A lab that wants to leave Slurm later shrinks the Slinky pool and grows the Kluge pool.

## What we kept

- The name Kluge. It is a joke in the spirit of `git`. The expansion "Kubernetes-Linux Unified Grid Engine" is retired. It described the first sketch and it is no longer true of the architecture.
- Researchers do not have to learn Pods, manifests, or `kubectl`.
- `#SBATCH` is accepted as an input format so existing scripts move over. It is parsed into the Kluge sentence. It is not a second language we extend.
- Jobs run detached. Ctrl-C stops log streaming. `kluge cancel` is what ends a job.
- The backend stays small: namespace, quota, Kueue for gang admission, standard Jobs, the cluster's existing shared filesystem for code. No custom scheduler.

## What we set aside

- **Ephemeral Slurm per user.** The original README's mechanism. It gives the systems team a second control plane. Slinky is that product and it is already open source.
- **Scale-from-zero as the reason to exist.** ParallelCluster has done this for years. Slinky NodeSets scale to zero with KEDA, and Karpenter removes the instances. Rebuilding it is not a product.
- **A measurement archive and a study policy as the first build.** Separating a bad GPU from a worse result matters for an automated research loop. It is not the thing a researcher feels on day one. The first build is the front door. The archive can sit on the run record later.
- **Putting Slurm in the path of someone who does not want Slurm.** Running Slinky underneath Kluge would mean operating Slurm so the interface can hide it. On a cluster that already has Slinky, Kluge is a second pool, not a client of `slurmrestd`.
- **Borrowing idle GPUs from Slinky.** Right, and easy to get wrong. A later controller can drain idle nodes above a floor and hand them back when Slurm has pending work. Kluge never preempts a running Slurm job. Not in the first build.
- **A new batch grammar that is not the command.** The prototype's `NAME` / `ENV {}` / `RUN` dialect, and `# kluge:` comments inside Python, both split the language from the CLI. The file is the sentence written one phrase per line.
- **A desktop UI before the CLI.** The PyQt window in `gui/` is a mock with hardcoded numbers. A menu-bar app comes after submit, logs, and declared output sync work in the CLI.
- **Invisible sync of the whole filesystem.** Later, and only for paths the run declares as outputs. Checkpoints stay on the cluster filesystem.

## December 2026: a Mac and a local cluster

The work through E22 was done with no cluster and no display. These were decided when both arrived.

- **Docker Desktop's Kubernetes, after an upgrade.** Docker Desktop 4.2 bundled Kubernetes 1.21 on one node. The owner approved moving to 4.47.0, the last release that supports macOS 13. Its Kubernetes runs in `kind` mode with three nodes on v1.31. A separate `kind` binary, Rancher Desktop, and k3d were not used. Another runtime needs the owner's permission. See [local](local.md).
- **Simulated GPUs are honest about being simulated.** The local pool's type is `sim`. A run on it proves the control path. It does not close E8-T3.
- **`done` meant "proven against a recording."** The controller had never met an API server. It could not authenticate to one, did not read status codes, and never read a run's state or logs back. Those tickets are not reopened. The missing behaviour is E24, specified first in [cluster](cluster.md) "The controller and the API server".
- **A `kubectl proxy` sidecar, not a TLS client.** The controller keeps its small plain-HTTP client. The sidecar owns the token and the CA. A TLS client is later.
- **The chart does not create storage.** The admin supplies the claim. The local cluster's nodes cannot see the Mac's files, so its claim is a small in-cluster NFS export. That is the local shared filesystem only. NFS is still not a laptop backend, as [storage](storage.md) says.
- **The Mac app is `swiftc`, `cargo`, and a shell script.** No Xcode project. It stays a view. It is built after the live path so that it shows a live run.
- **The load window is ST-UI.** The owner asked for it on 2026-12-14, in place of a web view of `kluge load --page`. ST-UI is the owner's private Skia widget kit. The window is a separate Cargo workspace that depends on it by path, so this public repository holds none of its source and still builds without it. The status item stays Swift, because ST-UI does not draw into the menu bar. See [desktop](desktop.md) "ST-UI".
- **The mount is macFUSE, for now.** The owner approved it. It is the last ticket in the order, read-only, and a File Provider extension can replace it later.
- **A run with no `on` is refused.** The controller answers `pool.shape`. The owner chose that over a CPU-only run on the reserved pool.
- **Accounts are local to the controller for now.** The owner chose that on 2026-12-15 over Kubernetes users, with AD/LDAP, Google, and GitHub to follow. Tokens and not passwords, so there is little to get wrong. See [identity](identity.md).
- **A run is private, or shared with groups named on it.** The owner chose that on 2026-12-15. It has to be the filesystem's rule and not only the API's, so a pod will run as its owner.

## Language

Rust, in one Cargo workspace. `kluge-check` holds the grammar and the checks. `kluge-cli` is the binary. `kluge-controller` is the webhook and the reconciler. The check functions are shared so the CLI and the controller cannot drift. Go is not used unless a later ticket has to extend Kueue itself. The Python files under `cli/` stay historical.

## The core

The product is the moment a Slurm script looks like a historical accident.

```bash
#SBATCH --nodes=4
#SBATCH --gpus-per-node=8
#SBATCH --gres=gpu:h100:8
#SBATCH --time=06:00:00
```

is the same fact as:

```bash
kluge run train.py on 8 h100 across 4 for 6 hours
```

A bad sentence is refused before it is queued, with the line, the reason, and the edit. Abbreviations are one letter. `#SBATCH` is an import, not the interface. The menu bar, the output sync, and the TUI do not do this. They stay off the critical path.

## Current scope

1. The sentence, the files, abbreviations, and errors that refuse a bad submit and can apply an unambiguous fix. The `kluge` binary performs that with no cluster.
2. Install onto an existing cluster: one chart, a tainted pool, Slinky untouched.
3. After the sentence is real, `status`, `logs`, and `cancel`.
4. The detachable TUI, `debug`, and `attach` are useful and already specified. They are not the core.
5. The desktop app follows the live path. It is not what makes Slurm look obsolete. The mount is last.
6. Now: the live build in [roadmap](roadmap.md). A local cluster, then the controller against a real API server, then the app.

Agents use the same commands and `--json`. There is no separate agent API while the commands are still changing.
