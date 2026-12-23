# Queue

Kluge does not implement a scheduler. Kueue admits. The kube-scheduler places pods. What Kluge decides is which queue and which priority a Job carries, and what to tell the researcher about the wait.

## Small jobs and one huge job

A job that wants most of the pool for weeks must not park hundreds of minute-long jobs behind it. Those short jobs must not park the large job forever either.

GPU-hours are `on` times `across` times `for`. The admin sets `queue.small`. A job at or under that size is small. Anything larger is large. The default is 32 GPU-hours.

The pool keeps a reserve for small jobs, `queue.reserve`, default 20% of allocatable GPUs. Small jobs may use that reserve while a large job is waiting. They may also use the main slice when no large job is owed a gap. A large job may use only the main slice. It does not take the reserve, and it does not preempt a running job.

A large job ages. Each minute it waits adds weight, up to `queue.ageCap`. When its weight passes the cap, the next free gap on the main slice that is big enough for it is held for it. New small jobs still run in the reserve. They do not reset the age, and they do not take the held gap. Once the large job is running, small jobs do not preempt it.

`place(waiting, pool, config)` returns each job's Kueue queue name and priority. The rendered Job already carries the queue label from E17-T5. This function fills the priority. Tests pass a recorded waiting list. No cluster.

On a live queue the priority label is Kluge's record and nothing more. Kueue v0.13 does not read `kueue.x-k8s.io/priority`. Every workload it makes has priority 0, and it admits in arrival order. Making Kueue order by what `place` decided is E24-T14, later.

## Temporary project priority

`project` is a phrase. Its letter is `p`. It names the work, not the billing account. `team` still charges.

An admin window has a name, an expiry, an ordered list of projects, and the people who may claim them. While the window is open, a claim of a listed project by a listed person is a request to compete ahead of normal work for the main slice. The small-job reserve stays reserved. A priority project does not spend it. After expiry, claims do not bump.

A claim that does not match an open window is not an error. The job runs at normal priority. The message says the window did not apply.

## The claim has to be the work

A person who usually works on project `x` can still submit a toy for project `q`. Claiming `project x` must not lift that toy.

The bump is a claim, not a right to run. The job is admitted either way. If the claim does not hold, the bump is withheld and the researcher sees why. The job is not refused. An uncertain check withholds the bump. A broken checker withholds the bump. Nothing in the check can lower a job below normal priority, and nothing can grant a priority the window did not list.

Evidence is bounded:

- the sentence, including `project`, `dir`, and `into`
- the paths under `dir`, not the world
- commit subjects that touch those paths
- the paths and keywords the admin attached to that project on the window

`review(claim, evidence) -> { applies, because }` is the function. The default reviewer matches admin paths and keywords. It does not call a model. An LLM reviewer is an optional plugin with the same inputs and the same return. Tests use a fixture reviewer. The plugin's prompt is not part of the core. If the plugin errors, `applies` is false.

The note names the files or commits the decision used. `--fix` does not rewrite `project`.

## What the researcher sees

`kluge load` is an exact word, like `menu`. It is not in the prefix tree.

It prints three blocks:

- **Cluster.** GPUs busy, free, and held for a waiting large job.
- **Mine.** This caller's running GPUs, and their waiting GPU-hours.
- **Waits.** For each of the caller's waiting jobs: estimated start, and estimated completion.

Start is the GPU-time ahead of that job in the bands it cannot jump, divided by the GPUs those bands can use. The GPU-time ahead is the waiting work before it in its band, and what every running job has left: its GPUs times `for` minus elapsed. A job on a full pool does not start before something ends. Completion is start plus `for`. A running job's completion is the remaining wall, `for` minus elapsed. These are queue estimates. They are not a prediction of how many epochs the training has left.

`kluge load --json` prints the same numbers as one JSON object, for the load window and for agents: `pool`, the machines as `GET /pool` gives them, `cluster` with `busy`, `free`, and `held`, `mine` with `running` and `waitingGpuHours`, `waits` with `name` and `number`, `startHours`, and `completionHours`, and `runs`, the rows of `GET /runs`.

Until the API knows its caller, which is E25-T3, every run is the caller's. Until the API reports the queue's age cap, `kluge load` plans with 60 minutes. A finished run is in `runs` and in no other block.

The same numbers are the web page. It is a view. It does not submit, cancel, or change priority. The desktop shell around that page is the load window in [desktop](desktop.md).

The page and `kluge load` read a recorded queue snapshot in tests: the waiting list, the pool, and the caller's name.
