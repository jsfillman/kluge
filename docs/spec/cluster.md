# Cluster

Kluge is a small addition to a Kubernetes cluster that already runs GPUs. The first install does not move GPUs that Slinky or Slurm already owns.

## What the admin does

Kueue and JobSet are prerequisites. The chart does not install them. The versions Kluge was last proven against are in [local](local.md) "Versions".

1. Choose GPU nodes that are not in the Slinky NodeSet.
2. Taint them `kluge.dev/pool=reserved:NoSchedule`.
3. Label them `kluge.dev/gpu=<type>`, one type per node for the first build.
4. Install the chart. It creates the namespace, the team's quota, a Kueue queue aimed at that taint, the controller, the validating webhook, and the controller's service account. That service account is the only principal allowed to tolerate the taint. The queue's ClusterQueue covers `nvidia.com/gpu`, `cpu`, and `memory`, because Kueue refuses a workload that requests a resource its queue does not cover. Only the GPU quota rations anything: it is `team.maxGpus`. The CPU and memory quotas are fixed at a million cores and a million Gi so that they never bind. The reserved machines are the limit on those.
5. Give researchers credentials that can create and read `Run` objects and cannot create Pods.
6. Provide a PersistentVolumeClaim in the `kluge` namespace, named by `team.claim`, that is the shared filesystem. The chart does not create storage. Every run pod and the controller mount that claim at `team.root`.

```bash
helm install kluge ./deploy/kluge \
  --set pool.gpu=h100 \
  --set team.root=/scratch/kernel-search
```

The controller's image is `ghcr.io/jsfillman/kluge-controller` on GitHub Packages, tagged with the commit it was built from. `deploy/image/push.sh` builds it for `linux/amd64`, pushes it, and prints the reference by digest. A cluster other than Docker Desktop's installs the chart with `--set controller.image=` that reference. The package is private, the owner's choice on 2026-12-17, so a node pulls it with a secret: `controller.imagePullSecrets` names it, and `image_pull_secret` in `deploy/image/lib.sh` makes it in the `kluge` namespace as `ghcr-pull`, from a file that holds a GitHub token. That token can read packages and nothing else, and it never goes into the repository or a values file. It refuses when the files the image is built from, the Cargo files and the three crates, have uncommitted changes, because the tag would not say what is in it. `deploy/image/push.sh --print` prints the tag it would push and does nothing else.

The chart is `deploy/kluge`. Installing it does not restart Slurm, edit `slurm.conf`, or change a Slinky NodeSet.

A namespace does not own nodes. The taint does. Any other service account that can tolerate `kluge.dev/pool` can take the GPUs, so the chart does not grant that toleration to users.

## What a run becomes

`kluge run` sends a `Run` to the API. The check endpoint validates it. On success the controller writes a Job (a JobSet when `across` is greater than 1) using a fixed Pod template:

- image from `use`
- argv from `run`
- GPU request from `on`
- completions and parallelism from `across`
- wall time from `for`, as the Job's active deadline
- no retry: `backoffLimit: 0` on the Job and on each child Job of a JobSet. A run whose command fails is failed once, as a Slurm batch job is
- working directory from `dir`
- the shared filesystem mounted read-write only at the team root
- tolerations for the Kluge taint and for `nvidia.com/gpu:NoSchedule`. Clouds put the second on every NVIDIA node, so that only pods that ask for a GPU land there. A Kluge pod always asks. No other toleration
- env from `with`, plus the compatibility environment below

Kueue admits the Job when the team's quota can hold every pod. The kube-scheduler places the pods. On a cloud cluster, Karpenter can add machines that already carry the Kluge taint and remove them when they are empty. On a static rack the nodes just sit there, reserved. Either way Kluge does not implement a scheduler.

## Runtime compatibility

These are part of the pod, not part of Slurm. They are what keeps an imported `#SBATCH` script from breaking on the first page of a training run.

- **`/dev/shm` is a memory volume.** `sizeLimit` is half the memory limit. If the script set no memory, the limit is `team.memory`, which defaults to 16Gi, and `/dev/shm` is half of that. The 64Mi Kubernetes default is never used.
- **CPU and memory are limits as well as requests.** The job is contained the way a Slurm cgroup contains it.
- **Stdout and stderr are files.** `--output` is the stdout path. `--error`, when set, is stderr. Otherwise stderr joins stdout. `%j` is the run's number, `%x` is the name, and `%n` is the node index. `into` remains the output directory when no file path was given.
- **`--chdir` is `dir`.** When an `#SBATCH` file sets neither, `dir` is the directory that contained the script. `SLURM_SUBMIT_DIR` is that path.
- **Every pod receives the allocation variables scripts actually read:** `SLURM_JOB_ID`, `SLURM_JOB_NAME`, `SLURM_NNODES`, `SLURM_JOB_NUM_NODES`, `SLURM_NODEID`, `SLURM_PROCID`, `SLURM_LOCALID`, `SLURM_NTASKS`, `SLURM_CPUS_PER_TASK`, `SLURM_GPUS_ON_NODE`, and `SLURM_SUBMIT_DIR`. `RANK`, `WORLD_SIZE`, `LOCAL_RANK`, `MASTER_ADDR`, and `MASTER_PORT` are set from the same index. The device plugin sets `CUDA_VISIBLE_DEVICES`. The expanded host list is `/kluge/hosts`.
- **A one-line `run` starts on every pod.** That is the torch shape: the same argv, different rank.
- **A script starts on node 0 only.** Other pods wait. `srun` on `PATH` writes the command to the shared filesystem, and the waiting pods exec it with their rank. This covers a batch script whose body calls `srun`. It is not an MPI process manager.
- **`--signal=B:<sig>@<seconds>` fires on node 0** that many seconds before the deadline. The deadline still kills the pod. No other signal syntax is accepted.
- **When `across` is greater than 1 and the pool advertises an RDMA device, the pod requests it.** The user does not write a flag for this.

These are the expected differences. Kluge does not copy them:

- `--export=ALL` is refused. The container starts from the image, plus `with`, plus the variables above. `--export=NONE` is the default. `--export=VAR1,VAR2` copies only those from the submit environment.
- The process runs under a uid that Kluge gave the researcher, and not their account on the lab's other machines. See [identity](identity.md) "Files". It does not see the host module tree or the host home directory. `module load` works only when the image contains it.
- No partitions, QOS, reservations, mail, licenses, or node lists chosen by the user.
- No PMI, no process steps, and no `srun` inside `srun`.

## How the pod carries it

`render_workload` writes the Job, or the JobSet, and then a ConfigMap named `{name}-kluge`.

- **Hosts.** The ConfigMap key `hosts` is mounted at `/kluge/hosts`. The lines are names a pod of the run can resolve. With `across` of 1 the one line is `localhost`. With `across` greater than 1 they are `{name}-workers-0-0.{name}` through `{name}-workers-{across-1}-0.{name}`. JobSet names each pod `{name}-workers-{index}-0` and puts it under the headless service `{name}`.
- **The script file.** A script run also stores the block as the key `script`, mounted at `/kluge/script`. When `across` is 1 and the run sets no stdout file and no signal, the container command is `bash --noprofile --norc /kluge/script`.
- **Node 0 and the others.** Any other script run uses `bash --noprofile --norc /kluge/launch` on every pod. The launch file exports `PATH="/kluge:${PATH}"`, redirects to `KLUGE_STDOUT` and `KLUGE_STDERR` when those are set, runs `/kluge/wait` when `RANK` is not `0`, and otherwise execs the script. `/kluge/srun` writes its arguments to `{dir}/.kluge/{number}/srun`, or under `KLUGE_RUN_DIR` when accounts set it,, each one quoted so that an argument with a space stays one argument, and then runs them, so node 0 runs the command too. `/kluge/wait` execs that line. The ConfigMap volume has `defaultMode: 365`, which is octal `0555`: a ConfigMap file is not executable by default, and `/kluge/wait` and `/kluge/srun` are run by name. The three files start with `#!/usr/bin/env bash`, because an image may keep bash somewhere other than `/bin`. The `bash:5` image keeps it in `/usr/local/bin`. A one-line `run` never uses these files. Its command is the argv on every pod. With accounts, every command is started through `sh` to set its umask.
- **Index.** `across` of 1 sets `RANK`, `LOCAL_RANK`, `SLURM_NODEID`, and `SLURM_PROCID` to `0`. `across` greater than 1 sets those four from the downward API field `metadata.labels['jobset.sigs.k8s.io/job-index']`. `WORLD_SIZE`, `SLURM_NNODES`, `SLURM_JOB_NUM_NODES`, and `SLURM_NTASKS` are `across`. `MASTER_ADDR` is the first line of the hosts file. `MASTER_PORT` is `29500`. `%j` expands to the run's number and `%x` to its name. `%n` is `0` when `across` is 1, and `$(RANK)` otherwise.
- **Output files.** `KLUGE_STDOUT` and `KLUGE_STDERR` are those expanded paths. When `into` is set and no stdout path was given, stdout is `{into}/%x-%j.out` and stderr joins it. A one-line `run` is not wrapped, so those variables are the file paths and the process stdout stays the kubelet log.
- **Signal.** `--signal=B:<sig>@<seconds>` sets `KLUGE_SIGNAL` to `<sig>` and `KLUGE_SIGNAL_AT` to the deadline minus `<seconds>`, or `0` when that would be negative. The launch file, on rank 0, sends `<sig>` to the script's process that many seconds after the start. Any other `--signal` value is `parse.sbatch`. The deadline still kills the pod.
- **Argv items are strings.** Every item of a one-line `run` is rendered under `command` in double quotes, with `\` and `"` escaped. The API server refuses a bare `true` or `1`. The fixed `bash` command lines are plain words and stay bare.
- **Env values are strings.** Every `value` under `env` is rendered in double quotes, with `\` and `"` escaped. The API server refuses a bare `0`.
- **Export.** `--export=NONE` stores no names. `--export=VAR1,VAR2` stores those names. `fill_export` copies values from the submit environment onto the pod. An unset name is skipped. `--export=ALL` stays refused.
- **Directory.** When an `#SBATCH` file sets neither `--chdir` nor `dir`, `dir` is the directory that contained the file. `SLURM_SUBMIT_DIR` is that path.
- **RDMA.** `request_rdma` sets the device when `across` is greater than 1 and the caller passes a device name. The pod requests one of that resource in `requests` and in `limits`.

The launch file is:

```bash
#!/usr/bin/env bash
export PATH="/kluge:${PATH}"
if [ -n "${KLUGE_STDOUT}" ]; then
  mkdir -p "$(dirname "${KLUGE_STDOUT}")"
  exec >>"${KLUGE_STDOUT}" 2>>"${KLUGE_STDERR:-${KLUGE_STDOUT}}"
fi
if [ "${RANK}" != "0" ]; then
  exec /kluge/wait
fi
bash --noprofile --norc /kluge/script &
child=$!
if [ -n "${KLUGE_SIGNAL}" ]; then
  (
    sleep "${KLUGE_SIGNAL_AT}"
    kill -s "${KLUGE_SIGNAL}" "${child}"
  ) &
fi
wait "${child}"
```

`/kluge/srun` is:

```bash
#!/usr/bin/env bash
dir="${KLUGE_RUN_DIR:-${SLURM_SUBMIT_DIR}/.kluge/${SLURM_JOB_ID}}"
mkdirs() { [ -z "$1" ] || [ -d "$1" ] || { mkdirs "${1%/*}" && mkdir "$1"; }; }
mkdirs "${dir}"
printf '%q ' "$@" > "${dir}/srun.tmp"
mv "${dir}/srun.tmp" "${dir}/srun"
"$@"
```

It makes only the directories that are missing, and looks before it makes each one. `mkdir -p` asks to make every part of the path. On an NFS mount that has not looked the name up yet, a request to make a home that exists, inside `home` that only root may write, is refused with `Permission denied`, not `File exists`, and busybox's `mkdir -p` stops there.

The file is written under another name and renamed, so a waiting pod never reads half a line.

`/kluge/wait` is:

```bash
#!/usr/bin/env bash
dir="${KLUGE_RUN_DIR:-${SLURM_SUBMIT_DIR}/.kluge/${SLURM_JOB_ID}}"
while [ ! -s "${dir}/srun" ]; do
  sleep 1
done
line=$(cat "${dir}/srun")
eval "exec ${line}"
```

## The Kluge API

The controller binary serves this API. Researchers do not get a kubeconfig.

| Method | Path | Body | Result |
| --- | --- | --- | --- |
| `POST` | `/check` | `{"text":"<phrases>"}`, or a spec JSON object as `/runs` takes | diagnostic JSON, or `[]` |
| `POST` | `/runs` | a spec JSON object | `{"name":"<name>","number":<n>,"also":[<n>]}` when admit accepts it. `also` is the numbers of the other runs with that name that are pending or running |
| `GET` | `/runs` | | a JSON array of rows, in number order: `number`, `name`, `state`, `exit`, `gpus`, `age`, `explain`, `across`, `for`, `owner`, `mine`. A run the caller may not read has no name, owner, exit code, or explain line. See [identity](identity.md) "Runs" |
| `GET` | `/runs/<name>/logs` | | the log text |
| `GET` | `/runs/<name>/explain` | | one diagnostic as JSON |
| `GET` | `/runs/<name>/attach` | | the pod to attach to |
| `GET` | `/whoami` | | `{"user":"<name>","groups":[],"admin":false}` |
| `GET` | `/pool` | | a JSON array of machines: `kind`, `gpus`, `count` |
| `DELETE` | `/runs/<name>` | | the run, as `train #42`. This is cancel |
| `POST` | `/admit` | an AdmissionReview of a `Run` | an AdmissionReview. A refusal's `status.message` is `{code} {command}` |

`<name>` in a path is a run's name or its number. See "Numbers".

In a row, `gpus` is the run's total, `across` is its machine count, and `age` and `for` are seconds. `for` is the wall time the run asked for. A row the controller rebuilt after a restart, from a Job it did not render, has `for` of 0.

A `Run` object's `spec.text` is the sentence. The CRD has no other spec fields, so a hand-written resource cannot add a volume, a capability, or a privileged flag.

`kluge` uses this API when it has an address. The address is `KLUGE_API`, or else the single line in `~/.kluge/api`. The file exists so a program that does not inherit a shell environment, such as the Mac app, finds the same cluster. With no address, `kluge run` prints the sentence and does not submit. The other verbs say they need a cluster. `--dry-run`, `--json`, `--strict`, and `--fix` are read wherever they appear on the line, with or without an address. With an address, `kluge run` posts the resolved spec to `/check` before it posts it to `/runs`. It sends the spec and not the sentence, because the sentence does not carry a script block.

A caller proves who they are with a token. See [identity](identity.md). The API is plain HTTP, so reach it through `kubectl port-forward` or a private network.

`sync` turns each admitted `Run` into the rendered YAML and asks a `Cluster` to create it. Tests use the in-memory `Cluster`. `KLUGE_APISERVER` selects the HTTP `Cluster`, which POSTs each document to the Kubernetes API. The tests do not start an apiserver; they record the request.

The same address is polled. Each poll GETs `/api/v1/nodes`, `/api/v1/pods`, and `/apis/kluge.dev/v1/namespaces/kluge/runs`. The node and pod lists replace the pool through `nodes_from`. Each Run's `spec.text` is admitted and synced once. When `KLUGE_APISERVER` is set, that sync also posts the rendered documents and stores the run name. A second poll does not post again. A recorded server is enough for the test. That poll does not close the one-real-GPU ticket.

The webhook listens on HTTPS port 8443. The controller mints a CA and a certificate whose names are `kluge-controller.kluge.svc` and `localhost`. The CA PEM, base64-encoded with no newlines, is `webhook.caBundle`. `POST /admit` on that listener is the same admission function as the plain HTTP route. That listener answers nothing else. The process prints the bundle, then the listen address. No cluster is required for that test.

Ctrl-C during `logs` stops the stream and does not call cancel. `kluge completion install` writes `~/.kluge/completion.bash`, `~/.kluge/completion.zsh`, and `~/.kluge/completion.fish`.

## The controller and the API server

Everything above this heading can be tested against a recorded server. This section is what a live API server requires. Its tickets are E24.

**Reaching it.** The controller speaks plain HTTP to `KLUGE_APISERVER`. In the chart that address is `127.0.0.1:8001`, a `kubectl proxy` sidecar in the controller pod. The sidecar holds the service-account token and the cluster CA. The controller holds neither. A TLS client inside the controller is a later ticket and is not needed for a first install.

**Reading a response.** The client reads the status line. A status of 400 or above is an error that carries the response body. A `Transfer-Encoding: chunked` body is decoded before it is parsed. A create is `POST` with `Content-Type: application/yaml`. An error from the API server is kept on the run as its explain line. It is not dropped.

**What the service account may do.** Cluster-wide: list nodes and pods. In the `kluge` namespace: get, list, and watch `runs`; create, get, list, and delete `jobs`, `jobsets`, and `configmaps`; get and list `pods` and `pods/log`; get and list Kueue `workloads`. On the one `ValidatingWebhookConfiguration` named `kluge-runs`: get and patch. On the one Secret named `kluge-accounts`: get and patch. Nothing else.

**The webhook.** The webhook's `clientConfig.service.port` is 8443. On start the controller patches its CA bundle into `kluge-runs`. Until that patch lands, `failurePolicy: Fail` refuses every `Run`. `webhook.caBundle` in the chart stays empty unless an admin pins one. When it is empty the chart renders no `caBundle` field, so an upgrade of the chart does not erase the one the controller patched.

**State.** Each poll also lists the Jobs, JobSets, and Kueue workloads in the `kluge` namespace, and reads that namespace's pods from the pod list. It lists the pods after the Jobs, because a pod ends before its Job says so. A run is `pending` while its Job is suspended or has no running pod, `running` when a pod is running, `succeeded` or `failed` from the Job's `Complete` or `Failed` condition (the JobSet's `Completed` or `Failed`), and `cancelled` after cancel. A pending run's explain line comes from the Kueue workload and the pod, through the function E18-T3 already tests. A run that is not pending has no explain line. A failed run's `exit` is the exit code of the pod that ended first with one that is not 0, and `null` when there is none. Other runs have `null`.

The controller keeps its runs in memory. After a restart the first poll rebuilds them from their records, below. A Job with no owner, or a JobSet, that no record names is a run too, with its name, its GPUs from the pod template, its state, and an age that starts at the restart. A `Run` object that already has a run is not posted again.

**Numbers.** Every submission is a new run with the next number, as in Slurm and Condor. A name is a label. Two runs may have the same one, and nothing is refused for its name being in use.

- The number is claimed before anything else is created, by creating the run's record: a ConfigMap named `run-<number>` with the label `kluge.dev/run: "<number>"`. The API server refuses a second one, so a number is never given twice. The record holds the run's name, owner, groups, GPUs, machine count, wall time, submit time, and the uid of its `Run` object if it has one.
- The Job or JobSet is named `<name>-<number>`, with the name cut to 40 characters so that the pod names fit, and carries the labels `kluge.dev/run` and `kluge.dev/name`. Its ConfigMap is `<name>-<number>-kluge`.
- `SLURM_JOB_ID` and `%j` are the number. `SLURM_JOB_NAME` and `%x` are the name.
- The highest number is also kept in `{team.root}/.kluge-cache/last-run`, whatever `volume.cache` says, so that a chart that is removed and installed again over the same files goes on counting. An output file or a launch directory is then never shared with an older run.
- In a command or a path, a number is that run. A name is the caller's latest run with that name. Cancel is stricter: a name is the one run with that name that is pending or running. When there are two, cancel answers 409, lists them, and cancels neither.
- The record is not deleted by cancel. A record with no Job and no JobSet when the controller starts is a cancelled run. That is where the cancelled mark lives.

**Logs.** `GET /runs/<name>/logs` returns the log of the run's rank-0 pod from `/api/v1/namespaces/kluge/pods/<pod>/log`. A run with no pod yet returns an empty body and status 200.

**Cancel.** `DELETE /runs/<name>` deletes the run's Job or JobSet with `propagationPolicy: Background`, then its ConfigMap. Deleting a Job that is already gone is not an error. A run that has succeeded or failed is not changed: cancel answers 400 and says how it ended. A name or number that is not a run answers 404.

**The team volume.** The pod mounts `team.claim` at `team.root`, read-write, and nowhere else. `dir` is the working directory inside that mount. The controller mounts the same claim at the same path, so a directory check is a stat of the real tree. It stats `dir` and `into` each time it checks a run. A controller given a list of directories instead, as the tests do, checks against the list.

**The pool route.** `GET /pool` returns the reserved machines the controller last read. `kluge run --fix` uses it for a `pool.shape` suggestion. With no address, `--fix` does not offer a shape rewrite, because it does not know the machine.

## Slinky beside Kluge

Slinky's nodes keep Slinky's taint. Kluge pods do not tolerate it. Kluge's nodes keep Kluge's taint. `slurmd` does not tolerate it. The two pools share an API server and nothing else.

A lab that later wants one pool shrinks the Slinky maximum and untaints machines into the Kluge pool, one node at a time, while it is idle. The other direction is the same operation in reverse. Automatic borrowing, with a floor that Slurm always keeps and a grace period before a node is given back, is a later controller. It is not part of install.

## Auth

The CLI talks to the Kluge API as the researcher. It does not ship a kubeconfig that can create arbitrary Pods. The controller is the only writer of Jobs in the namespace. `team` on the spec is checked against the researcher's memberships. `dir` and `into` stay inside that team's root. Accounts, tokens, and who may read a run are in [identity](identity.md).

## What the admin can set

| Setting | Effect |
| --- | --- |
| `pool.gpu` | GPU type label the queue selects |
| `team.root` | Prefix for `dir` and `into` |
| `team.maxWall` | Ceiling for `for` |
| `team.names` | Teams a run may name with `team`. Empty means any |
| `team.maxGpus` | Quota ceiling |
| `team.memory` | Memory limit of a run that names none. Default `16Gi` |
| `auth.provider` | `local`, the default, or empty for an API that asks nobody who they are. See [identity](identity.md) |
| `team.claim` | Name of the PersistentVolumeClaim mounted at `team.root`. Default `team` |
| `controller.image` | Controller image. Default `kluge-controller:latest` |
| `controller.pullPolicy` | Default `IfNotPresent` |
| `controller.proxyImage` | The `kubectl` image of the proxy sidecar. Default `registry.k8s.io/kubectl:v1.31.1` |
| `controller.nodeSelector`, `controller.tolerations` | Where the controller pod may run. Empty by default |
| `image.allow` | Registries or repositories that may be pulled |
| `image.requireDigest` | Floating tags become `image.denied` instead of a warning |

Defaults are chosen so a single-team install needs the pool and the filesystem root and nothing else.
