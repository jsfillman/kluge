# CLAUDE.md

@AGENTS.md

AGENTS.md above is the process and it is binding. This file only adds what Claude Code needs to know about this checkout and this machine. If the two ever disagree, AGENTS.md wins and this file is the bug.

## Orientation

- The product is `docs/spec/`. The work is `docs/tickets/README.md`. Read the board, take the current ticket, stop when it is done.
- Rust workspace: `kluge-check` (grammar, checks, rendering), `kluge-cli` (the `kluge` binary), `kluge-controller` (API, webhook, poll loop). Chart in `deploy/kluge`. Mac app in `macos/`: a Swift status item, and `macos/kluge-desk`, the load window, which is a separate Cargo workspace drawn with ST-UI.
- `cli/`, `containers/`, `gui/`, `jobs/`, `k8s/`, `supervisord.conf` are the 2025 Slurm-on-Kubernetes sketches. Historical. Do not extend, do not fix, do not cite. `oai/`, `k8s/misc/`, and `cli/kluge-image.py` are the owner's untracked scratch files. Leave them alone.
- `main` is still the old sketch. All current work is on `cursor/kluge-readme-b58d` (draft PR #1) until the owner merges it.

## Commands

```bash
cargo test --workspace                       # everything; about 45 s cold on this Mac
cargo test -p kluge-controller --test poll   # one test file
cargo run -q -p kluge-cli -- run train.py on 8 h100 across 4 for 6h
helm template kluge deploy/kluge --set pool.gpu=h100 --set team.root=/scratch/kernel-search
swiftc -o /tmp/KlugeMenu macos/KlugeMenu/main.swift   # compile check only
cargo test --manifest-path macos/kluge-desk/Cargo.toml  # the load window; needs the ST-UI checkout
```

ST-UI is the owner's private repository. Its checkout is `~/Documents/repos/jsfillman/simian-terminal/st-ui`, which is `../simian-terminal/st-ui` from here. Read it, depend on it by path, and never copy its source into this public repository or change that checkout.

## This machine

- Intel MacBook Pro, 8 threads, 16 GB, macOS 13.7, Xcode 15.2 (Swift 5.9), Rust stable.
- Docker Desktop 4.47.0 (engine 28.4, cgroup v2, a 6-CPU 12 GB VM). It is the last release for macOS 13. Never update it. The 4.2.0 app is backed up at `~/.docker-desktop-4.2.0-backup`.
- The local cluster is Docker Desktop's Kubernetes in `kind` mode: `desktop-control-plane`, `desktop-worker`, `desktop-worker2`, v1.31.1, context `docker-desktop`. See `docs/spec/local.md`. If it is down, `docker desktop start` and wait for the nodes. Do not reset it.
- Use `/usr/local/bin/kubectl.docker` (1.34). The plain `kubectl` on `PATH` is 1.23.
- The kubeconfig also holds real clusters (`cixstix`, `do-sfo3-uplevel`). Only ever use `--context docker-desktop`.
- Memory is the limit. Keep local runs at `team.memory: 256Mi`, small images (`busybox`, `python:3.12-alpine`), and at most the two workers. Do not run `cargo build` and a cluster bring-up at the same time.
- macFUSE 5.5.0 is installed and approved (2026-12-15). `kluge mount DIR` uses it.
- A reboot of the Mac recreated the local cluster empty (2026-12-15). `deploy/local/up.sh`, `image.sh`, and `install.sh` bring it back in about two minutes.
- Images are `linux/amd64` and are built natively here. An Apple-silicon builder is a later concern.
- Warp has the Screen Recording permission (checked 2026-12-14). `screencapture` still fails with `could not create image from display` while the Mac is locked or its display is asleep. Check before a screenshot ticket and ask the owner to unlock it.

## Habits that matter here

- Red before green, and paste both. A proof is commands and output, not a summary.
- A simulated GPU is labelled simulated in the proof. E8-T3 is not closed by this machine.
- Spec first. If the live cluster contradicts the spec, stop and write the conflict. Do not patch the chart to get past it.
- Do not commit or push unless asked.
