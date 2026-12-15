# Desktop

The Mac app is a view. It shows what `kluge menu` and `kluge load` print. It has no control that submits, cancels, syncs, attaches, or changes priority. The menu's contents are specified in [language](language.md) "Menu bar". The load numbers are specified in [queue](queue.md) "What the researcher sees". This document is the shell around them.

## The bundle

`macos/build.sh` builds `target/Kluge.app` with `swiftc` and `cargo`. There is no Xcode project and no Swift package.

- `Contents/MacOS/KlugeMenu` is the compiled `macos/KlugeMenu/main.swift`. It is the status item.
- `Contents/MacOS/kluge` is the release `kluge` binary. The shell runs that file. It does not search `PATH`, because an app started from Finder does not have the shell's `PATH`.
- `Contents/MacOS/kluge-desk` is the load window, built from `macos/kluge-desk`.
- `Info.plist` sets `LSUIElement`, so there is no Dock icon.
- The bundle is ad-hoc signed. It is not notarized. Distribution is not specified yet.

The app targets the Mac it is built on. The first build is x86_64 on macOS 13. A universal binary waits for a second builder.

## ST-UI

The load window is drawn with ST-UI, the owner's Skia widget kit, at the owner's direction on 2026-12-14. ST-UI is a private repository with a proprietary license, and this repository is public. So:

- `macos/kluge-desk` is its own Cargo workspace. `cargo test --workspace` at the root does not build it and does not need ST-UI.
- It depends on ST-UI by path: `../simian-terminal/st-ui` beside this repository's directory. `macos/build.sh` says so when the checkout is missing, and then builds the bundle without the window.
- No ST-UI source is copied into this repository. `kluge-desk` uses its panels, labels, knobs, and colour tokens through its public API.

The status item stays one Swift file. ST-UI draws windows. It does not draw into the menu bar.

## The address

The app does not read a shell environment. `kluge` finds the API address in `~/.kluge/api`, as [cluster](cluster.md) "The Kluge API" says. With no address the menu title is `kluge 0` and the load window says there is no cluster.

## The status item

Every five seconds the shell runs `kluge menu`. The first line is the title. Each following line is an item. With an address, `kluge menu` builds its screen from `GET /runs`. `kluge menu --screen FILE` still reads a file.

## The load window

The last menu item but one is `Load`. It starts `kluge-desk` from the bundle, or brings its window forward if it is already open. `Load` and `Quit` are the only items that are not text from `kluge menu`. Neither one changes a run.

`kluge-desk` is a view of two commands. Every two seconds it runs `kluge load --json` and, for the selected run, `kluge logs NAME`. It runs the `kluge` beside it in the bundle. It holds no address and makes no request of its own. With an address, `kluge load` builds its snapshot from `GET /runs` and `GET /pool`. `kluge load --snapshot FILE` still reads a file.

The window shows:

- **The pool.** One cell for each GPU, grouped by machine count and size as `GET /pool` reports them. A busy cell takes the colour of its run. The cells are filled in the order of the run list. They show how many GPUs are busy and whose they are. They do not claim which machine a run is on, because the API does not say.
- **What is waiting.** Under the pool, one outlined cell for each GPU a waiting run asks for, in that run's colour. They are outside the pool's boxes because they are not GPUs.
- **Two gauges.** The share of the pool that is busy, and the share that is the caller's. They are ST-UI knobs used as dials. They do not take the mouse.
- **The numbers of `kluge load`.** Busy, free, held, the caller's running GPUs and waiting GPU-hours.
- **The runs.** Name, number, state, GPUs, age, and an estimate: for a waiting run its start, for a running run its end. Live runs come first, then finished runs, youngest first. A click on a row selects it. Selecting is the only thing a click does.
- **The selected run.** Its explain line, and the tail of its log.

It has no control that submits, cancels, syncs, attaches, or changes priority. When `kluge load --json` fails, the window says what `kluge` said and keeps the last picture dimmed. It does not animate. It draws when a read, a click, or a resize changes the picture, and sleeps between them.

`kluge-desk --png FILE` draws one frame into a PNG and exits without opening a window. `--data FILE` reads the JSON from a file and not from `kluge`. `--log FILE` does the same for the selected run's log. `--scale N` sets the pixels for each point, 2 unless given. `--kluge PATH` names the `kluge` to run when it is not beside the program. They exist so the drawing can be looked at and tested. A PNG made this way is a rendering. It is not a screenshot and closes no screenshot ticket.

## Screenshots

`macos/screenshot.sh` starts the app, opens the menu or the window, and writes a PNG with `screencapture`. The terminal that runs it needs the Screen Recording permission. Warp on this Mac has it. The Mac also has to be unlocked with its display awake. A locked screen makes `screencapture` fail with `could not create image from display`. The script checks both and says which one is missing.

- `docs/proofs/E10-T3.png` is the open status item with at least one live run from the local cluster.
- `docs/proofs/E22-T3.png` is the load window over the same cluster, with at least one running and one waiting run.

## The mount

A mount of the cache is E19-T7. On macOS that is either macFUSE, which is a kernel extension, or a File Provider extension, which needs a signed app and a developer team. The owner chose macFUSE for now. A File Provider can replace it later without changing the protocol.

Installing macFUSE is the owner's step: the installer asks for a password, the extension is allowed in System Settings, and the Mac restarts. `kluge mount DIR` then presents the cache at `DIR` and `umount DIR` ends it. `mount` is an exact word, like `files`. It is not in the prefix tree. It is the same protocol as `kluge files`: listing reads metadata, and opening one file fetches that file's chunks or that one object and nothing else. The mount is read-only in the first build.

- The command stays in the foreground. `umount DIR` or Ctrl-C ends it, with exit code 0. It makes `DIR` when it is not there.
- Object names appear beside the cached files. The list is read again when it is more than two seconds old, so a file a run writes shows up.
- What is opened is kept by digest in `~/.kluge/chunks` and is not fetched again. Nothing removes old entries yet.
- The list has no times. A file's time in the mount is when the mount first saw it as it is.
- When the cluster does not answer, the last list stays, a file already fetched still opens, and any other gives an input/output error.
- `kluge` loads macFUSE when `mount` runs and is not linked to it. Every other command works on a Mac without it.
