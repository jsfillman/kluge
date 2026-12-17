# Local cluster

A laptop cluster for the proof of concept. It is a real API server, a real scheduler, real Kueue, and real kubelets. The GPUs are simulated. It exists so the live path in [cluster](cluster.md) can be exercised without a rack.

It was first written for one machine: an Intel MacBook Pro, 8 threads, 16 GB, macOS 13.7. Nothing here needs a bigger machine. Nothing here is a benchmark.

## Docker Desktop

The cluster is Docker Desktop's own Kubernetes. Docker Desktop is 4.47.0, the last release that supports macOS 13. Do not update it: 4.49 and later need macOS 14. Automatic updates are off.

Kubernetes is enabled in `kind` mode with three nodes. Docker Desktop creates and owns the node containers. There is no `kind` binary and no script that creates or deletes the cluster. Resetting it is Docker Desktop's "Reset cluster".

| Fact | Value on 2026-12-14 |
| --- | --- |
| Engine | 28.4.0, cgroup v2 |
| VM | 6 CPUs, 12 GB |
| Kubernetes | v1.31.1 |
| Context | `docker-desktop` |
| `kubectl` | `/usr/local/bin/kubectl.docker`, v1.34.1. The `kubectl` first on `PATH` is 1.23 and is not used |
| Idle cost | about 0.8 GB across the three node containers |

The previous Docker Desktop, 4.2.0, is kept at `~/.docker-desktop-4.2.0-backup`. Its bundled Kubernetes was 1.21, which is why it was replaced.

## Shape

`deploy/local/up.sh` prepares the cluster Docker Desktop made. It does not create it. Every script in `deploy/local` names the context `docker-desktop` on every command and touches no other.

| Node | Role | Taint | Label | Advertises |
| --- | --- | --- | --- | --- |
| `desktop-control-plane` | API server, Kueue, JobSet, the Kluge controller, the team volume's server | its own | none | nothing |
| `desktop-worker` | reserved pool | `kluge.dev/pool=reserved:NoSchedule`, `nvidia.com/gpu:NoSchedule` | `kluge.dev/gpu=sim` | `nvidia.com/gpu: 4` |
| `desktop-worker2` | reserved pool | the same | the same | `nvidia.com/gpu: 4` |

The pool is two machines of four GPUs. That is the smallest pool that has both a per-machine shape and an `across`.

Kueue, JobSet, the Kluge controller, and the volume server tolerate the control-plane taint and select that node. Nothing but a run lands on a worker.

## Simulated GPUs

There is no device plugin. `up.sh` gives the workers the taint a cloud puts on a GPU node, and patches each worker's status to advertise the extended resource `nvidia.com/gpu: 4`. The scheduler and Kueue count it exactly as they count a real device. A pod that requests it is placed and runs. Nothing sets `CUDA_VISIBLE_DEVICES`, and no process can use a GPU.

The patch was tried on this cluster on 2026-12-14. Both workers reported 4 allocatable. A node that restarts may forget it, so `up.sh` applies it every time.

The GPU type is `sim`, not `h100`. A transcript from this cluster cannot be mistaken for one from a GPU node.

This is not a mock of the cluster. It does not close E8-T3. E8-T3 needs a device plugin and a process that sees a GPU.

## Storage

The node containers do not see the Mac's filesystem, and a `hostPath` is a different directory on each node. A run with `across 2` needs one tree on both machines.

`deploy/team-volume/` is therefore a small NFSv4 server in the `kluge` namespace, and a `ReadWriteMany` PersistentVolume and claim named `team` that point at it. It assumes nothing about Docker Desktop, so the DigitalOcean scripts of [E28](../tickets/epics/E28.md) use it as it is:

- `server.yaml` keeps the files on a volume of the cluster's default storage class. The server runs on a node without the `kluge.dev/gpu` label and tolerates the control-plane taint, so here it lands on the control-plane node.
- The server's Service takes whatever address the cluster gives it. The kubelet mounts NFS from the node and cannot resolve a cluster DNS name, so `lib.sh` reads that address and writes it into the PersistentVolume.
- `lib.sh` has `team_volume_up` and `team_volume_down`. Each runs with the caller's `k`, which names the cluster.

The node's kernel must have an NFS server. The VM's kernel has it built in. The export is `secure`: a run cannot open a low port, so it cannot speak NFS to the server and claim another uid. `team.root` is `/scratch/kluge`.

This is the local cluster's shared filesystem and nothing more. The laptop does not mount it. `volume.cache: team` in the local values lets the controller offer it as [storage](storage.md) "The team root as the store" says. To look at the tree from the Mac, `kubectl exec` into the server pod.

## Install

`deploy/local/image.sh` builds `kluge-controller:dev` for `linux/amd64` and makes it available to the nodes. The nodes cannot pull from Docker Desktop's image store, so the script saves the image and imports it into each node with `ctr`.

`deploy/local/install.sh` installs the chart with `deploy/local/values.yaml` and runs `team_volume_up`.

```yaml
pool:
  gpu: sim
team:
  root: /scratch/kluge
  maxGpus: 8
  memory: 256Mi   # from E24-T3
volume:
  cache: team     # from E19-T9
controller:
  image: kluge-controller:dev
  nodeSelector:
    node-role.kubernetes.io/control-plane: ""
  tolerations:
    - key: node-role.kubernetes.io/control-plane
      effect: NoSchedule
```

`team.memory` is small because the VM has 12 GB. A sentence that names no memory would otherwise ask for 16Gi and never schedule.

The researcher's address is a port-forward: `kubectl.docker --context docker-desktop -n kluge port-forward svc/kluge-controller 8080:8080`, then `KLUGE_API=127.0.0.1:8080`. The API asks for a token: `kubectl.docker --context docker-desktop -n kluge exec deploy/kluge-controller -c controller -- kluge-controller user add NAME` prints one, and `kluge login` keeps it. See [identity](identity.md).

A new NFSv4 server holds every write for its grace period, in case the clients of an earlier server come back for their locks. A new install has none. The server starts with a grace period of 10 seconds instead of 90. Nothing ends it from outside: a write to `/proc/fs/nfsd/v4_end_grace` while the server was starting panicked the VM's kernel, four times in four installs on 2026-12-16. The kernel also spends about 30 seconds looking for `nfsdcld` before the grace period starts, so a run started within 40 seconds of `install.sh` can show `running` and print nothing for that long.

## Remove

`deploy/local/down.sh` removes the runs, the chart, the team volume, Kueue, and JobSet, and then the taints, labels, and simulated GPUs. The cluster itself stays. What was on the team volume is gone.

It goes in this order, because each step needs the next thing still running:

1. The runs and their Jobs and JobSets. Kueue and JobSet release them.
2. The controller, which has the team volume mounted. The script waits until no pod but the volume's server is left.
3. The volume, with its server. A server that goes first leaves a mount that no node can drop, and the namespace stays `Terminating`.
4. The chart and the `kluge` namespace. Kueue releases the queue.
5. Kueue and JobSet. Deleting Kueue first leaves finalizers that nothing can clear.

If a pod does not go away, the script names it and stops before step 3.

## Versions

Kubernetes is whatever Docker Desktop 4.47.0 provisions, v1.31.1. `deploy/local/versions.env` pins the other two:

- Kueue is the newest release that serves `kueue.x-k8s.io/v1beta1` and runs on Kubernetes 1.31 and on 1.36, the version of the DigitalOcean test in [E28](../tickets/epics/E28.md). Kueue 0.20 stops serving `v1beta1`, so the newest is a 0.19.
- JobSet is the newest release that serves `jobset.x-k8s.io/v1alpha2` and installs on 1.31.

Runs on 1.31 means the E24-T9 transcript passes on this cluster. Runs on 1.36 means the release says so, because this Mac cannot show it.

Kueue is one pin for both clusters, so the test on DigitalOcean runs the Kueue proven here. JobSet cannot be: from 0.11 its `JobSet` definition carries a validation rule that the 1.31 API server refuses, and the releases before 0.11 do not claim 1.36. The DigitalOcean scripts pin their own JobSet, the newest that serves `v1alpha2`, and the day there starts with the E24-T9 transcript on it.

Today they are Kueue v0.19.16 and JobSet v0.10.1. The proofs for E23-T1 and E28-T2 record how they were chosen. A change to either is a change to that file and a new run of the E24-T9 transcript.

## What this cluster proves, and what it does not

| Proves | Does not prove |
| --- | --- |
| The chart installs and the controller reaches the API server | A GPU process runs |
| The webhook refuses a bad `Run` | RDMA, or any device plugin |
| Kueue admits, and holds a job that does not fit | Wall-clock behaviour of a week-long job |
| A Job and a two-machine JobSet reach `Succeeded` | Image pulls from a private registry |
| `status`, `logs`, `cancel`, `explain` on live objects | Privacy on another file server. Here it rests on NFS with Unix uids |
| The rank, the hosts file, and `srun` across two pods | Slinky beside Kluge, or a production filesystem |
