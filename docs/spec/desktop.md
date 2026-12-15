# Desktop

The Mac app is a view. It shows what `kluge menu` and `kluge load` print. It has no control that submits, cancels, syncs, attaches, or changes priority. The menu's contents are specified in [language](language.md) "Menu bar". The load numbers are specified in [queue](queue.md) "What the researcher sees". This document is the shell around them.

## The bundle

`macos/build.sh` builds `target/Kluge.app` with `swiftc` and `cargo`. There is no Xcode project and no Swift package.

- `Contents/MacOS/KlugeMenu` is the compiled `macos/KlugeMenu/main.swift`.
- `Contents/MacOS/kluge` is the release `kluge` binary. The shell runs that file. It does not search `PATH`, because an app started from Finder does not have the shell's `PATH`.
- `Info.plist` sets `LSUIElement`, so there is no Dock icon.
- The bundle is ad-hoc signed. It is not notarized. Distribution is not specified yet.

The app targets the Mac it is built on. The first build is x86_64 on macOS 13. A universal binary waits for a second builder.

## The address

The app does not read a shell environment. `kluge` finds the API address in `~/.kluge/api`, as [cluster](cluster.md) "The Kluge API" says. With no address the menu title is `kluge 0` and the load window says there is no cluster.

## The status item

Every five seconds the shell runs `kluge menu`. The first line is the title. Each following line is an item. With an address, `kluge menu` builds its screen from `GET /runs`. `kluge menu --screen FILE` still reads a file.

## The load window

The last menu item is `Load`. It opens one window that holds a web view of the page `kluge load --page` prints. With an address, `kluge load` builds its snapshot from `GET /runs` and `GET /pool`. `kluge load --snapshot FILE` still reads a file. The window reloads when it is opened. It has no other control.

`Load` and `Quit` are the only items that are not text from `kluge menu`. Neither one changes a run.

## Screenshots

`macos/screenshot.sh` starts the app, opens the menu or the window, and writes a PNG with `screencapture`. The terminal that runs it needs the Screen Recording permission. Warp on this Mac has it. The Mac also has to be unlocked with its display awake. A locked screen makes `screencapture` fail with `could not create image from display`. The script checks both and says which one is missing.

- `docs/proofs/E10-T3.png` is the open status item with at least one live run from the local cluster.
- `docs/proofs/E22-T3.png` is the load window over the same cluster.

## The mount

A mount of the cache is E19-T7. On macOS that is either macFUSE, which is a kernel extension, or a File Provider extension, which needs a signed app and a developer team. The owner chose macFUSE for now. A File Provider can replace it later without changing the protocol.

Installing macFUSE is the owner's step: the installer asks for a password, the extension is allowed in System Settings, and the Mac restarts. `kluge mount DIR` then presents the cache at `DIR` and `umount DIR` ends it. `mount` is an exact word, like `files`. It is not in the prefix tree. It is the same protocol as `kluge files`: listing reads metadata, and opening one file fetches that file's chunks or that one object and nothing else. The mount is read-only in the first build.
