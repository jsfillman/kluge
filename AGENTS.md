# AGENTS.md

This file is the process. The specs in `docs/spec/` are the product. The tickets in `docs/tickets/` are the only work. Follow them strictly. Do not deviate.

## What you may do

Take the single ticket named by `docs/tickets/README.md` as the current ticket. It is the first `open` row on the board whose dependencies are all `done`. A row whose status is `blocked-on-cluster` or `later` is not `open` and is never current.

Finish that ticket in one change:

1. Quote the spec. The ticket names a section. Read it. The proof's first lines are that citation. If the ticket and the spec disagree, stop. Leave the ticket `open` and write the conflict at the top of `docs/proofs/<id>.md`. Do not write Rust. The spec wins.
2. If the spec is silent on a behavior the ticket needs, stop the same way. Do not invent the behavior in code or in a drive-by spec edit.
3. Red. Add only the tests the ticket names. Run the command the ticket names. The tests must fail for the reason the ticket names. Paste that failure into the proof. A compile error counts as red only for a ticket that says so.
4. Green. Write the minimum code that makes those tests pass. Do not add helpers, flags, crates, or error codes for a later ticket.
5. Re-run the same command. Paste the pass, the exit code, and the artifact the ticket names into `docs/proofs/<id>.md`.
6. Set that ticket's `Status` to `done`. Update the status column on `docs/tickets/README.md`. Do not start the next ticket in the same change.

A human must be able to re-run the proof command and get the same pass. Prose that says the tests passed is not a proof.

## What you may not do

- Do not implement a ticket that is not the current ticket.
- Do not skip the red run. A test written after the code does not count.
- Do not mark a ticket `done` without its proof file in the same change.
- Do not change phrase letters, verb letters, diagnostic codes, the pod template rules, or the roadmap unless the current ticket says to edit the spec first. Edit the spec, then the tests.
- Do not copy ST-UI source into this repository. It is private and this repository is public. `macos/kluge-desk` uses it by path. See [docs/spec/desktop.md](docs/spec/desktop.md) "ST-UI".
- Do not extend the Python under `cli/`. Do not add Go. Do not add a second implementation of a check that already lives in `kluge-check`.
- Do not build Slinky borrowing, a study policy, or an agent API beyond `--json` while those tickets are not `open`. The Mac app is E26 and is built when its tickets are current.
- Do not "improve" the grammar, the diagnostics, or the cluster layout while passing a ticket.
- Do not weaken a test, delete an assertion, or mark a live-cluster ticket done by mocking the cluster.
- Do not prompt for a product decision the spec already made.
- Do not run `kubectl` or `helm` against any context but `docker-desktop`. Pass `--context docker-desktop` (or `--kube-context docker-desktop`) on every command. This machine's kubeconfig also holds real clusters.
- Do not update Docker Desktop past 4.47.0, reset its cluster, swap it for another runtime, or change a system permission. Stop and ask the owner. macFUSE is approved, but its install needs the owner's password, an approval in System Settings, and a restart. When E19-T7 reaches that step, stop and ask.

## Statuses

| Status | Meaning |
| --- | --- |
| `open` | Can be built here. Current when it is the first such row with its dependencies `done` |
| `done` | Its proof file exists and re-runs |
| `blocked-on-cluster` | Needs a node with a real GPU. The local cluster does not close it |
| `later` | Planned. Not current |

`blocked-on-display` is retired. This machine has a display. A screenshot still needs the Mac unlocked and its display awake. If it is locked, stop and ask.

## Live tickets

A ticket that says **Live** has two proofs in one file. The unit proof is red and green from `cargo test`, as above. The live proof is the named commands against the local cluster in [docs/spec/local.md](docs/spec/local.md), with their output and exit codes. Both are required.

The local cluster's GPUs are simulated. Every live proof says so on its first line after the citation: `Pool: docker-desktop, 2 machines of 4 sim (simulated).` A real API server with a simulated resource is not a mock. A recorded server, an in-memory `Cluster`, or a fixture is, and closes no live proof.

If the live cluster refuses something the spec says should work, the spec is wrong or silent. Stop as in rules 1 and 2 and write the refusal at the top of the proof. Do not patch around it in the chart.

A screenshot proof is a PNG written by `macos/screenshot.sh` on this machine. A mock-up or a rendering does not count.

## Workspace

Rust, stable toolchain, one Cargo workspace.

| Crate | Owns |
| --- | --- |
| `kluge-check` | Grammar, resolution, diagnostics, local checks, cluster checks over a fixture, Job rendering |
| `kluge-cli` | Binary, completion, file edits for `--fix`, HTTP client |
| `kluge-controller` | `Run` CRD, webhook, reconciler |

| Path | Owns |
| --- | --- |
| `deploy/kluge` | The chart. YAML |
| `deploy/local` | Scripts and values for the local cluster. Shell and YAML |
| `macos` | The Mac app, built by `macos/build.sh`. `macos/KlugeMenu` is the Swift status item. `macos/kluge-desk` is the load window: Rust, drawn with ST-UI, its own Cargo workspace outside the one above |

A file under these paths changes only when the current ticket names it.

## Proof file

`docs/proofs/<ticket-id>.md` contains, in order:

1. Spec citation (path and heading).
2. Red command, exit code, and the lines that show the failure.
3. Green command, exit code, and the lines that show the pass.
4. The live commands, their output, and their exit codes, for a ticket that says **Live**.
5. The extra artifact the ticket asks for, if any.

Do not commit a proof for a ticket you did not finish.
