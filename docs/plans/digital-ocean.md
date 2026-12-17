# A brief real-GPU test on DigitalOcean

Status: a plan. Nothing here has been run. No cluster, node, or disk is created, and no DigitalOcean context is used, until the owner says to start. [AGENTS.md](../../AGENTS.md) allows no context but `docker-desktop`, and its exception for this test is written when that word is given.

It closes [E8-T3](../tickets/E8-T3.md), which needs one real GPU. Facts and prices are from DigitalOcean's documentation, read on 2026-12-15. Check them again on the day.

## Why not this Mac

It has an Intel HD 630 and a Radeon Pro 560. Docker Desktop's Linux VM sees neither: there is no `/dev/dri` in it and no display device on its PCI bus. Docker passes a GPU to containers only on Windows with WSL 2. Vulkan in a Mac container goes through krunkit, which needs Apple silicon and macOS 14. Vulkan in this VM would be a software renderer on the CPU, which proves no more than the simulated GPUs do.

Neither card would answer the question anyway. Kluge asks Kubernetes for `nvidia.com/gpu`, and what is unproven is NVIDIA's device plugin, the driver in the container, and CUDA running as an ordinary user.

## What it has to prove

1. The five steps of E8-T3: a one-GPU run succeeds, its log shows, a cancel stops one, an `#SBATCH` file submits, and `on 32` is refused and fixed.
2. The process sees the GPU: `nvidia-smi`, and a PyTorch matrix multiply on `cuda`.
3. It does so as uid 20001 with no capabilities. This is the likeliest thing to fail, and nothing local can show it.
4. `across 2` on two machines: one `torch.distributed` all-reduce with NCCL.
5. A cancelled run frees its GPU, and the next run gets it.
6. A run that asks for more memory than the GPU has fails, and `kluge run` returns its code.

Not tested: eight GPUs in one machine, RDMA, speed, and a long run.

## The cluster

A new cluster for this test alone, deleted afterwards. An existing one is not used: Kluge installs Kueue, JobSet, and an admission webhook, which act on a whole cluster.

| Piece | Choice | Price |
| --- | --- | --- |
| Region | Toronto, TOR1. The only one with the small NVIDIA cards | |
| GPU nodes | 2 of `gpu-4000adax1-20gb`, RTX 4000 Ada, 20 GB, one GPU each | $0.76 an hour each |
| CPU node | 1 with 4 CPUs and 8 GB, for Kueue, JobSet, the controller, and the file server | under $0.10 an hour, to confirm |
| Control plane | One replica. High availability is on by default from 1.36 and is turned off | included |
| Kubernetes | 1.36, where the NVIDIA device plugin is on by default. From 1.37 it has to be turned on | |
| Disk | 10 GB, for the team volume | cents |

If there are no RTX 4000s that day, the L40S is $1.57 an hour, in Toronto too.

## Cost

Two GPU nodes are $1.52 an hour. Three hours is about **$5**, and the stop is **$20**.

DigitalOcean bills by the second from creation to deletion, and bills a node that is switched off. I know of no setting that stops spending at a limit, so the limit is time:

- The CPU part is built and checked first. GPU nodes are added last and removed first.
- `down.sh` is written and tried on the CPU part before any GPU node exists.
- A timer on the Mac removes the GPU nodes three hours after they are created, whatever else is happening. The Mac has to stay awake for it, so the owner also sets a reminder, and a billing alert at $10.

## Work to do before, all of it local

Each is a ticket, and the first three can be proven on Docker Desktop.

1. **Tolerate `nvidia.com/gpu:NoSchedule`.** DigitalOcean puts that taint on every NVIDIA node. Kluge's pods tolerate only `kluge.dev/pool`, so today no run would start. The local workers get the same taint, which proves it. Kueue's flavor needs it too.
2. **Newer Kueue and JobSet.** Done in E28-T2. Kueue v0.19.16 runs on both clusters and is the last line that serves `v1beta1`. JobSet from 0.11 does not install on 1.31, so the local cluster has v0.10.1 and the DigitalOcean scripts pin v0.13.1, which serves `v1alpha2` and builds against 1.37. The day starts with the E24-T9 transcript on it. Moving Kluge to Kueue's `v1beta2` is a later change, and not needed for the test.
3. **A file server that is not tied to Docker Desktop.** Done in E28-T3: `deploy/team-volume/` takes the cluster's address and default storage class, `do-block-storage` there, and a node without the `kluge.dev/gpu` label. So the GPU nodes must carry that label and the CPU node must not. It also starts the server with a 10-second grace period, because ending it from outside panicked Docker Desktop's kernel, and DigitalOcean's may do the same.
4. **`deploy/digitalocean/`:** `up.sh`, `gpu-up.sh`, `gpu-down.sh`, and `down.sh`. They use a kubeconfig file of their own, so that the real clusters on this Mac are not in reach.
5. **The controller image in a registry.** It is `linux/amd64` already.

## The file server

DigitalOcean's own NFS does not fit. It is not in Toronto, and it maps root to nobody, so the controller cannot make homes there. See [identity](../spec/identity.md) "Files". The test uses the small server that the local cluster uses, on a DigitalOcean disk.

It needs the node's kernel to have an NFS server, which is not known. It is checked on the CPU node, before any GPU node is paid for. If it is missing, the server becomes one that runs outside the kernel, and that is proven before going on.

Making Kluge work on a file server that maps root to nobody is a separate question, and matters for a lab that wants DigitalOcean's NFS for real.

## The day

| Step | Stop if |
| --- | --- |
| 1. Cluster with the CPU node, Kueue, JobSet, the file server, Kluge | The file server or the webhook does not work |
| 2. `down.sh`, then step 1 again | Anything is left behind |
| 3. The timer, then the GPU nodes. Wait for `nvidia.com/gpu: 1` on both | 30 minutes pass without it |
| 4. The six proofs above, one at a time, into `docs/proofs/E8-T3.md` | Three hours pass |
| 5. `gpu-down.sh`, at once | |
| 6. Anything that needs no GPU, then `down.sh` | |
| 7. List clusters, nodes, disks, load balancers, and images. All gone | |

The API is reached by port-forward. There is no load balancer and no public address for it.

## What the owner does

1. Says to start, and agrees to the $20 stop.
2. Checks that the account may create GPU nodes. New accounts may have to ask, so this is worth doing early.
3. Makes an API token for this test that expires in a week, and gives it to `doctl` themselves. It does not go in the chat or this repository. It is deleted afterwards.
4. Sets the billing alert.

## Sources

- [GPU worker nodes](https://docs.digitalocean.com/products/kubernetes/details/supported-gpus/), [GPU prices](https://docs.digitalocean.com/products/droplets/details/pricing/), [regions](https://docs.digitalocean.com/products/droplets/details/availability/), [taints](https://docs.digitalocean.com/products/kubernetes/details/managed/)
- [NFS with Kubernetes](https://docs.digitalocean.com/products/kubernetes/how-to/use-nfs-storage/), [NFS regions](https://docs.digitalocean.com/products/nfs/details/availability/)
- [Docker Desktop's virtual machines](https://docs.docker.com/desktop/features/vmm/), [krunkit](https://minikube.sigs.k8s.io/docs/drivers/krunkit/)
