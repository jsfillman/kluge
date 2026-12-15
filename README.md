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

The grammar, the checks, the Job rendering, the queue policy, and the storage protocol are implemented and tested as pure functions: `cargo test --workspace`. The controller and the chart have been proven only against recorded requests. They have not yet run on a cluster. That work is the live build in the [roadmap](docs/spec/roadmap.md): a [local cluster](docs/spec/local.md) with simulated GPUs, the controller against a real API server, then the [Mac app](docs/spec/desktop.md). Until E24-T9 is `done`, the `helm install` below is a description, not a tested path.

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
