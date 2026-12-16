# Kluge

<p align="center">
  <img src="./assets/kluge-logo-8122426.png" alt="Kluge" width="240">
</p>

A researcher-facing way to run GPU jobs on a Kubernetes cluster that already exists.

```bash
kluge run train.py on 8 h100 across 4 for 6 hours into results
```

The systems team installs one chart and taints a pool of GPU nodes. Researchers never write a manifest. Slurm and Slinky can keep running on the other nodes. The name is a joke, in the same spirit as `git`.

The design is in [docs/spec](docs/spec/README.md). The build order is the [ticket board](docs/tickets/README.md). Agents follow [AGENTS.md](AGENTS.md): one ticket at a time, a failing test before the code, and a proof another person can re-run.

This repository still contains the early sketches (container builds, static manifests, a prototype submitter, a desktop mock). Those files are not the system described here.

## Where it stands

The grammar, the checks, the Job rendering, the queue policy, and the storage protocol are implemented and tested as pure functions: `cargo test --workspace`. The controller and the chart also run on a real API server: a [local cluster](docs/spec/local.md) of three nodes with real Kueue and JobSet, where the GPUs are simulated. Submit, queueing, status, logs, cancel, and an `#SBATCH` file across two machines are proven there in [docs/proofs/E24-T9.md](docs/proofs/E24-T9.md). No run has yet seen a real GPU. That is E8-T3 and it needs a GPU node. The [Mac app](docs/spec/desktop.md) is a menu-bar item and a load window over the same commands. `kluge files`, `kluge fetch`, and `kluge mount` move files between the laptop and the cluster's [team root](docs/spec/storage.md). The API asks for a [token](docs/spec/identity.md). It is plain HTTP and is reached by port-forward. A run is not yet private: any run can read the whole team root.

On a Mac with Docker Desktop's Kubernetes:

```bash
deploy/local/up.sh        # the reserved pool, simulated GPUs, JobSet, Kueue
deploy/local/image.sh     # build the controller image and load it into the nodes
deploy/local/install.sh   # the chart and the team volume
```

Then make yourself a user and sign in:

```bash
kubectl --context docker-desktop -n kluge exec deploy/kluge-controller -c controller -- kluge-controller user add ada
kluge login               # paste the token
```

## For researchers

A run is one sentence. The same words are a command, a `*.kluge` file, or the defaults in a `Klugefile`. Each word has a unique first letter, so `kluge r train.py o 8 h100 a 4 f 6h` is the same command. Closing the terminal does not stop the job.

```text
kluge run train.py on 8 h100 across 4 for 6 hours
kluge status
kluge logs ablation
kluge cancel ablation
kluge watch
```

An existing `#SBATCH` script is a reader input: `kluge run job.sbatch` translates the headers it understands and refuses the rest with the line quoted.

## For the cluster

Kluge is a namespace, a queue, and a controller on stock Kubernetes. The reserved nodes carry a taint that only Kluge's service account tolerates. Slinky does not schedule there. Researchers cannot create Pods directly, so the checks cannot be skipped with `kubectl`.

```bash
helm install kluge ./deploy/kluge
```

The chart is [`deploy/kluge`](deploy/kluge).

## Specs

| Doc | What it decides |
| --- | --- |
| [Decisions](docs/spec/decisions.md) | What this session kept, and what it set aside |
| [Language](docs/spec/language.md) | The sentence, the files, abbreviations, completion |
| [Checks](docs/spec/checks.md) | Client and server diagnostics, fixes, security |
| [Cluster](docs/spec/cluster.md) | Install, the reserved pool, the live API server, how Slinky coexistence works |
| [Storage](docs/spec/storage.md) | Cache, object store, and the hybrid |
| [Queue](docs/spec/queue.md) | Small-job reserve, project priority, the load view |
| [Local](docs/spec/local.md) | The laptop cluster and its simulated GPUs |
| [Desktop](docs/spec/desktop.md) | The Mac app |
| [Roadmap](docs/spec/roadmap.md) | What is in the first build, and what waits |
