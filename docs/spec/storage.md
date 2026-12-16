# Storage

The researcher has one tree, the team root. `dir` is the working tree. `into` is the declared outputs. The laptop is not a copy of that tree, and the pod does not mount the laptop.

NFS is not a backend. Neither is sshfs. Both turn every stat and every lock into a WAN round trip, and a training run then looks hung. Kluge has two backends behind the same paths. The admin picks them. The default is both at once.

## The cache

The cache is for the working tree: source, configs, and anything under `dir` that is not a declared output and is not over the spill size.

It is a content-addressed chunk service over HTTP.

- `PUT /chunks/{digest}` writes bytes. A `Content-Range` continues a chunk that did not finish. The digest is the whole chunk, so a retry of a finished chunk is the same request.
- `GET /chunks/{digest}` returns one chunk.
- `PUT /files/{path}` records the digest, size, and mode. The path is relative to the team root.
- `GET /files?prefix=` lists metadata. It does not return file bodies.

There is no POSIX lock on the wire. A file is immutable once its digest is recorded. Replacing it writes a new digest. The laptop keeps a read cache of chunks it has already fetched.

`kluge files DIR` materializes that working tree into a local directory and writes changes back as chunks. That directory is the drive. A FUSE or macOS file-provider mount is the same protocol with a kernel presentation. The mount is not required for the protocol.

## The object store

The object store is S3-shaped. It is for declared outputs and for any other file over `volume.spill`. A multi-gigabyte checkpoint stays in the bucket. The laptop does not mirror the bucket after a run.

- `PUT /objects/{key}` writes one object. The key is the path relative to the team root.
- `GET /objects/{key}` returns that object and nothing else.
- `HEAD /objects/{key}` returns size and digest.
- `GET /objects?prefix=` lists keys, sizes, and digests. It does not return bodies.

A run record stores those keys. `kluge outputs NAME` prints them. `kluge fetch NAME PATH` downloads one object into a local file. There is no command that downloads every object under a run.

## Hybrid

This is the install a lab actually wants.

| Path | Backend | Laptop |
| --- | --- | --- |
| Under `dir`, not under `into`, at or under `volume.spill` | Cache | Materialized by `kluge files`, or by the mount |
| Under `into` | Object | Listed. Bytes move only on `kluge fetch` or on opening that one file |
| Over `volume.spill`, wherever it sits under the team root | Object | Same as `into` |
| On the team root but outside `dir` and `into` | Cluster filesystem only | Not in the manifest. A checkpoint that was not declared is not copied home |

`classify(spec, files, spill)` returns that table. `files` is a list of paths and sizes. The digest is computed only for a file whose bytes are handed to the publisher. An omitted path is not read.

The pod still mounts the team root, read-write, and nowhere else. The cache service and the bucket are how that root is backed for the laptop and, when the admin points the root at them, for the pod. Kluge does not add a second mount and does not copy the root onto the laptop.

## The team root as the store

The first build has no separate chunk service and no bucket. With `volume.cache: team` the controller answers both protocols itself, over the team root it already has mounted. There is one copy of the tree. A file a run writes is a file the laptop can list, and a file the laptop writes is a file a run can open.

- **What is offered.** The files under the `dir` and the `into` of every run the controller has accepted, and any file that came in through the API. Nothing else under the team root is listed or read. The controller keeps that list in `.kluge-cache` at the team root, so it survives a restart. `.kluge`, `.kluge-cache`, and symbolic links are never listed.
- **Cache or object.** A file under an `into`, or over `volume.spill`, is an object. Any other offered file is in the cache. No file is in both lists.
- **Digests.** A file's digest is computed when it is listed and remembered until its size or time changes. A file over `volume.spill` is listed with an empty digest, because hashing a checkpoint to list it would read all of it. `HEAD` on that one object computes it.
- **A chunk** is the bytes of a file that has that digest now. A chunk that was put and not yet recorded waits in `.kluge-cache/chunks`. A `Content-Range` is accepted where the last one stopped. `PUT /files/{path}` then writes the file in one rename, so a run never opens half of it.
- **Paths.** A path is relative to the team root. `..`, an absolute path, a name that starts with `.kluge`, and a path that leaves the root through a link are refused with 400. A path is percent-encoded on the wire.
- **`GET /runs/{name}/outputs`** lists the objects under that run's `into`.

This is no more access than submitting a run already gives: a run mounts the same tree read-write. With accounts, both are held to what the caller's uid may do. A file the caller cannot read is not listed, and a path they cannot write answers 403. See [identity](identity.md) "Files".

`volume.bucket` and a separate chunk service keep the protocol and are not built.

## Admin settings

| Setting | Effect |
| --- | --- |
| `volume.cache` | `team` offers the team root through the controller. Empty, the default, means nothing is offered to the laptop and these paths answer 404 |
| `volume.bucket` | Bucket and prefix for objects. Not built. Empty means declared outputs stay on the cluster filesystem, where `volume.cache: team` offers them |
| `volume.spill` | Size above which a file is an object even when it is not under `into`. Default `1Gi` |
| `team.root` | Unchanged. Both backends are paths under it |

## Commands

`kluge files`, `kluge mount`, `kluge outputs`, and `kluge fetch` are exact words, like `menu`. They are not in the prefix tree.

- `kluge files DIR` fills `DIR` from the cache and writes changes back as chunks. It remembers the digest each file had when it last ran. A file that changed on one side is copied to the other. A file that changed on both sides is left alone on both, named in the output, and the exit code is 1. A path that is an object on the cluster is not written by `kluge files` in either direction, so a fetched checkpoint does not go back over a newer one. Drag and drop is that same protocol. A file dropped onto the working tree is a cache put when `classify` says cache, and an object put when it says object. A file dragged out of an object name is `kluge fetch` of that one key. A drop never copies the rest of the bucket, and a drop outside the team root is refused.
- `kluge mount DIR` is the same tree through macFUSE, read-only. See [desktop](desktop.md) "The mount".
- `kluge outputs NAME` prints the object list for that run.
- `kluge fetch NAME PATH` downloads that one object, byte for byte, to `PATH` under the current directory.

None of them submit, cancel, or sync a run. Sync remains the CLI action that publishes the manifest. The menu bar only lists the object names it was given.
