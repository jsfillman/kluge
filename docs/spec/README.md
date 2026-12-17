# Kluge specs

These documents are the current design. The early files at the root of the repository are not.

| Doc | Contents |
| --- | --- |
| [decisions.md](decisions.md) | The session's decisions, including the ones that were reversed |
| [language.md](language.md) | Command sentence, batch file, `Klugefile`, abbreviations, completion |
| [checks.md](checks.md) | Parser and server checks, the diagnostic format, `--fix`, security |
| [cluster.md](cluster.md) | What gets installed, reserved nodes, Slinky beside Kluge |
| [storage.md](storage.md) | Cache, object store, and the hybrid a lab actually runs |
| [queue.md](queue.md) | Small-job reserve, project priority, and the load view |
| [local.md](local.md) | The laptop cluster: `kind`, simulated GPUs, what it proves |
| [desktop.md](desktop.md) | The Mac app: bundle, status item, load window, screenshots |
| [roadmap.md](roadmap.md) | Build order |

Execution order is [the ticket board](../tickets/README.md). [AGENTS.md](../../AGENTS.md) is the development process.

If a spec and a sketch in `cli/`, `k8s/`, or `gui/` disagree, the spec wins.
