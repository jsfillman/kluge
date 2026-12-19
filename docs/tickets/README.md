# Tickets

Do the current ticket and stop. [AGENTS.md](../../AGENTS.md) is the process. The specs in `docs/spec/` are the behavior.

The current ticket is the first row that is `open` and whose dependencies are all `done`. `blocked-on-cluster` and `later` rows are never current. The statuses are defined in AGENTS.md.

Applied to the rows below, that rule gives this order from here: E23-T1, E23-T2, E24-T1, E24-T2, E24-T10, E24-T3, E24-T11, E24-T4, E24-T12, E24-T5, E24-T13, E24-T15, E24-T6, E24-T7, E25-T5, E24-T8, E25-T1, E25-T2, E25-T6, E24-T17, E24-T9, E26-T1, E26-T2, E22-T4, E26-T3, E10-T3, E22-T3, E23-T3, E19-T9, E19-T7, E25-T4, E24-T16, E27-T1, E27-T2, E27-T3, E25-T7, E25-T8, E28-T1, E27-T5, E28-T2, E28-T3, E28-T5, E29-T1. E10-T3 and E19-T7 sit high on the board and wait on later rows. The reasoning is in [roadmap.md](../spec/roadmap.md) "The live build".

| Id | Status | Depends | Title |
| --- | --- | --- | --- |
| [E0-T1](E0-T1.md) | done | — | Cargo workspace |
| [E1-T1](E1-T1.md) | done | E0-T1 | Prefix matching |
| [E1-T2](E1-T2.md) | done | E1-T1 | `on`, `for`, and `with` values |
| [E1-T3](E1-T3.md) | done | E1-T2 | Files and the `Klugefile` |
| [E1-T4](E1-T4.md) | done | E1-T3 | Three layers |
| [E1-T5](E1-T5.md) | done | E1-T4 | Resolved sentence |
| [E1-T6](E1-T6.md) | done | E1-T5 | `#SBATCH` reader |
| [E2-T1](E2-T1.md) | done | E1-T1 | Diagnostic JSON |
| [E2-T2](E2-T2.md) | done | E2-T1 | Text rendering |
| [E2-T3](E2-T3.md) | done | E1-T6, E2-T2 | Local checks |
| [E2-T4](E2-T4.md) | done | E2-T3 | `--fix` |
| [E3-T1](E3-T1.md) | done | E1-T5 | Argv |
| [E3-T2](E3-T2.md) | done | E2-T4, E3-T1 | Flags before any cluster |
| [E3-T3](E3-T3.md) | done | E3-T1 | Completion candidates |
| [E4-T1](E4-T1.md) | done | E1-T4 | Job and JobSet rendering |
| [E4-T2](E4-T2.md) | done | E4-T1 | Fixed pod template |
| [E4-T3](E4-T3.md) | done | E4-T2, E11-T2 | Runtime compatibility |
| [E5-T1](E5-T1.md) | done | E2-T1, E4-T1 | Pool checks |
| [E5-T2](E5-T2.md) | done | E5-T1 | Path checks |
| [E5-T3](E5-T3.md) | done | E5-T1 | Image, name, and auth |
| [E6-T1](E6-T1.md) | done | E5-T3 | Admission uses `kluge-check` |
| [E6-T2](E6-T2.md) | done | E4-T2, E6-T1 | Reconcile a `Run` to a Job |
| [E6-T3](E6-T3.md) | done | E6-T1 | Check endpoint |
| [E7-T1](E7-T1.md) | done | E6-T2 | Helm chart |
| [E8-T1](E8-T1.md) | done | E3-T2, E6-T3 | Submit and dry-run |
| [E8-T2](E8-T2.md) | done | E8-T1 | Status, logs, cancel |
| [E8-T3](E8-T3.md) | blocked-on-cluster | E8-T2, E7-T1 | One real GPU |
| [E9-T1](E9-T1.md) | done | E8-T2 | `watch` model |
| [E9-T2](E9-T2.md) | done | E8-T2, E5-T1 | `explain` |
| [E9-T3](E9-T3.md) | done | E8-T2 | `debug` and `attach` |
| [E10-T1](E10-T1.md) | done | E9-T3 | Output selection |
| [E10-T2](E10-T2.md) | done | E10-T1 | View model, no window |
| [E10-T3](E10-T3.md) | done | E10-T2, E26-T2 | Menu-bar shell |
| [E11-T1](E11-T1.md) | done | E3-T1, E2-T3 | The binary speaks the sentence |
| [E11-T2](E11-T2.md) | done | E1-T6, E11-T1 | Block-quoted scripts |
| [E12-T1](E12-T1.md) | done | E11-T2 | Repeatable `with` |
| [E12-T2](E12-T2.md) | done | E12-T1 | Script and hosts files |
| [E12-T3](E12-T3.md) | done | E12-T2 | Pod index |
| [E12-T4](E12-T4.md) | done | E12-T3 | Launch, wait, and srun |
| [E12-T5](E12-T5.md) | done | E12-T4 | Output files, signal, and export |
| [E12-T6](E12-T6.md) | done | E12-T5 | RDMA request |
| [E12-T7](E12-T7.md) | done | E12-T6 | Directory of the sbatch file |
| [E13-T1](E13-T1.md) | done | E12-T7, E6-T3 | Check and admit over HTTP |
| [E13-T2](E13-T2.md) | done | E13-T1 | Sync |
| [E13-T3](E13-T3.md) | done | E13-T2, E7-T1 | Chart objects |
| [E13-T4](E13-T4.md) | done | E13-T1, E11-T1 | The CLI uses the API |
| [E13-T5](E13-T5.md) | done | E13-T4, E3-T3, E8-T2 | Completion install and Ctrl-C |
| [E14-T1](E14-T1.md) | done | E10-T2 | Menu layout |
| [E14-T2](E14-T2.md) | done | E14-T1 | macOS status item |
| [E15-T1](E15-T1.md) | done | E13-T2, E5-T1 | The pool from node and pod lists |
| [E15-T2](E15-T2.md) | done | E15-T1, E13-T3 | Webhook certificate |
| [E15-T3](E15-T3.md) | done | E15-T1, E13-T2 | Poll nodes and runs |
| [E16-T1](E16-T1.md) | done | E15-T2, E13-T1 | Admit over TLS |
| [E16-T2](E16-T2.md) | done | E15-T3, E13-T2 | A polled run is posted |
| [E17-T1](E17-T1.md) | done | E16-T2 | Status table |
| [E17-T2](E17-T2.md) | done | E17-T1 | Log stream |
| [E17-T3](E17-T3.md) | done | E15-T1 | GPU prefix |
| [E17-T4](E17-T4.md) | done | E3-T3, E17-T3 | Completion |
| [E17-T5](E17-T5.md) | done | E4-T3, E7-T1 | Kueue queue |
| [E17-T6](E17-T6.md) | done | E5-T1, E7-T1 | Quota from the chart |
| [E17-T7](E17-T7.md) | done | E5-T2 | Directories on disk |
| [E17-T8](E17-T8.md) | done | E12-T5, E13-T4 | Export values |
| [E18-T1](E18-T1.md) | done | E17-T1, E9-T1 | Watch frame |
| [E18-T2](E18-T2.md) | done | E18-T1, E9-T2, E9-T3, E13-T4 | Explain, debug, and attach on the API |
| [E18-T3](E18-T3.md) | done | E18-T2 | Pending reasons |
| [E19-T1](E19-T1.md) | done | E10-T1 | Classify a path |
| [E19-T2](E19-T2.md) | done | E19-T1 | Chunk cache |
| [E19-T3](E19-T3.md) | done | E19-T1 | Object store |
| [E19-T4](E19-T4.md) | done | E19-T2, E19-T3 | Publish the hybrid manifest |
| [E19-T5](E19-T5.md) | done | E19-T4, E17-T1 | `outputs` and `fetch` |
| [E19-T6](E19-T6.md) | done | E19-T2 | The working directory |
| [E19-T8](E19-T8.md) | done | E19-T4 | Drag and drop |
| [E19-T7](E19-T7.md) | done | E19-T6, E19-T9, E22-T3 | Mount |
| [E19-T9](E19-T9.md) | done | E19-T6, E23-T3 | The controller offers the team root |
| [E20-T1](E20-T1.md) | later | E8-T3 | Borrow idle Slinky nodes |
| [E20-T2](E20-T2.md) | later | E17-T1, E8-T3 | A failed machine is not a result |
| [E20-T3](E20-T3.md) | later | E1-T6 | Arrays and dependencies |
| [E20-T4](E20-T4.md) | later | E13-T4 | An agent API beyond `--json` |
| [E21-T1](E21-T1.md) | done | E17-T5 | Small reserve and aging |
| [E21-T2](E21-T2.md) | done | E21-T1 | Project windows |
| [E21-T3](E21-T3.md) | done | E21-T2 | The claim has to be the work |
| [E21-T4](E21-T4.md) | done | E21-T1, E21-T3, E17-T5 | Priority on the Job |
| [E22-T1](E22-T1.md) | done | E21-T1, E17-T1 | Load and estimates |
| [E22-T2](E22-T2.md) | done | E22-T1 | Web page |
| [E22-T3](E22-T3.md) | done | E22-T2, E10-T3, E26-T3 | Desktop shell |
| [E22-T4](E22-T4.md) | done | E22-T1, E26-T2 | A waiting job waits for the running work too |
| [E23-T1](E23-T1.md) | done | E7-T1 | Local cluster |
| [E23-T2](E23-T2.md) | done | E23-T1 | Controller image |
| [E23-T3](E23-T3.md) | done | E23-T2, E22-T3 | Remove the chart without stranding a pod |
| [E24-T1](E24-T1.md) | done | E23-T2, E16-T2 | Read a real response |
| [E24-T2](E24-T2.md) | done | E24-T1 | Reach the API server |
| [E24-T10](E24-T10.md) | done | E24-T2 | Env values are strings |
| [E24-T3](E24-T3.md) | done | E24-T10 | Team volume and default memory |
| [E24-T11](E24-T11.md) | done | E24-T3, E17-T7 | Directories on the mounted tree |
| [E24-T4](E24-T4.md) | done | E24-T2 | A webhook the API server can call |
| [E24-T12](E24-T12.md) | done | E24-T4, E2-T3 | The server repeats the invariants |
| [E24-T5](E24-T5.md) | done | E24-T3, E24-T4 | Kueue admits what Kluge renders |
| [E24-T13](E24-T13.md) | done | E24-T5 | The host names resolve |
| [E24-T15](E24-T15.md) | done | E24-T5 | A failed run fails once |
| [E24-T6](E24-T6.md) | done | E24-T5, E18-T3 | Run state from live objects |
| [E24-T7](E24-T7.md) | done | E24-T6, E17-T2 | Logs from the pod |
| [E25-T5](E25-T5.md) | done | E24-T7 | The stream prints each line once and ends |
| [E24-T8](E24-T8.md) | done | E24-T6 | Cancel deletes |
| [E24-T16](E24-T16.md) | done | E24-T8, E25-T4 | Every run has a number, and a cancel survives a restart |
| [E24-T17](E24-T17.md) | done | E24-T13, E25-T6 | The launch files run |
| [E24-T9](E24-T9.md) | done | E24-T7, E24-T8, E24-T13, E25-T2, E25-T6, E24-T17 | First-build acceptance on the local cluster |
| [E24-T14](E24-T14.md) | later | E24-T9 | Kueue reads the priority |
| [E25-T1](E25-T1.md) | done | E3-T2, E13-T4 | Flags without an address |
| [E25-T2](E25-T2.md) | done | E25-T1, E24-T2 | `--fix` asks the pool |
| [E25-T4](E25-T4.md) | done | E25-T2 | A typed command takes arguments |
| [E25-T7](E25-T7.md) | done | E25-T4 | Quotes in a one-line `run` |
| [E25-T8](E25-T8.md) | done | E25-T7 | `kluge run` ends as the run did |
| [E25-T6](E25-T6.md) | done | E25-T2 | The binary reads the Klugefile |
| [E25-T3](E25-T3.md) | done | E27-T2 | Caller identity. Built as E27 |
| [E26-T1](E26-T1.md) | done | E24-T9, E14-T2 | The app bundle |
| [E26-T2](E26-T2.md) | done | E26-T1, E25-T1 | Menu and load from the live API |
| [E26-T3](E26-T3.md) | done | E26-T2, E22-T4 | The load window is ST-UI |
| [E27-T1](E27-T1.md) | done | E24-T16 | Accounts and tokens |
| [E27-T2](E27-T2.md) | done | E27-T1 | A run has an owner and groups |
| [E27-T3](E27-T3.md) | done | E27-T2 | A pod runs as its owner |
| [E27-T4](E27-T4.md) | later | E27-T2 | LDAP and AD, GitHub, and Google |
| [E27-T5](E27-T5.md) | done | E27-T3 | srun makes its directory on a fresh mount |
| [E28-T1](E28-T1.md) | done | E27-T3 | A run tolerates the GPU taint |
| [E28-T2](E28-T2.md) | done | E28-T1, E27-T5 | Kueue and JobSet for 1.31 and 1.36 |
| [E28-T3](E28-T3.md) | done | E28-T2 | A file server that is not tied to Docker Desktop |
| [E28-T5](E28-T5.md) | open | E28-T3 | The controller image on GitHub Packages |
| [E29-T1](E29-T1.md) | done | E27-T3 | Passwords and sessions |
| [E29-T2](E29-T2.md) | later | E29-T1 | The log of each machine of a run |
| [E29-T3](E29-T3.md) | later | E29-T2 | A run's outputs, for a viewer |
| [E29-T4](E29-T4.md) | later | E29-T3 | A run's metrics |
| [E29-T5](E29-T5.md) | later | E29-T4 | What an admin sees: machines and accounts |
| [E29-T6](E29-T6.md) | later | E29-T5 | The controller serves the workbench |

## Epics

| Epic | Tickets | Starts when |
| --- | --- | --- |
| [E0 Workspace](epics/E0.md) | E0-T1 | Now |
| [E1 Grammar](epics/E1.md) | E1-T1 … E1-T6 | E0 is done |
| [E2 Checks](epics/E2.md) | E2-T1 … E2-T4 | E1 has produced phrases |
| [E3 CLI](epics/E3.md) | E3-T1 … E3-T3 | The library can resolve a sentence |
| [E4 Jobs](epics/E4.md) | E4-T1, E4-T2, E4-T3 | A spec exists without a cluster |
| [E5 Cluster checks](epics/E5.md) | E5-T1 … E5-T3 | Diagnostics and the spec exist |
| [E6 Controller](epics/E6.md) | E6-T1 … E6-T3 | Checks are pure functions |
| [E7 Chart](epics/E7.md) | E7-T1 | The controller's objects are known |
| [E8 Wire-up](epics/E8.md) | E8-T1 … E8-T3 | CLI and check endpoint exist |
| [E9 Daily verbs](epics/E9.md) | E9-T1 … E9-T3 | Submit works against a fake API |
| [E10 Desktop](epics/E10.md) | E10-T1 … E10-T3 | The daily verbs exist. Not the core. E10-T3 follows E26-T2 |
| [E11 The sentence](epics/E11.md) | E11-T1, E11-T2 | The binary speaks it. E11-T2 is a script block |
| [E12 The pod](epics/E12.md) | E12-T1 … E12-T7 | The rendered YAML contains the files and the indexes |
| [E13 The API](epics/E13.md) | E13-T1 … E13-T5 | Localhost API |
| [E14 Menu bar](epics/E14.md) | E14-T1, E14-T2 | Layout and the Mac shell |
| [E15 The controller reads](epics/E15.md) | E15-T1 … E15-T3 | Recorded node lists and a localhost API. E8-T3 stays blocked |
| [E16 Close the loop](epics/E16.md) | E16-T1, E16-T2 | TLS admit and posting a polled Run. E8-T3 stays blocked |
| [E17 The daily record](epics/E17.md) | E17-T1 … E17-T8 | Status, logs, prefix, completion, Kueue, quota, directories, export |
| [E18 The rest of the verbs](epics/E18.md) | E18-T1 … E18-T3 | Watch frame, API verbs, pending reasons |
| [E19 Artifact storage](epics/E19.md) | E19-T1 … E19-T8 | Cache, objects, hybrid. The mount, E19-T7, is macFUSE and is last |
| [E20 Later](epics/E20.md) | E20-T1 … E20-T4 | Planned. Not current |
| [E21 Queue policy](epics/E21.md) | E21-T1 … E21-T4 | Small-job reserve, aging, project bump |
| [E22 Load view](epics/E22.md) | E22-T1 … E22-T4 | Cluster, mine, and the wait. E22-T3 follows E10-T3. E22-T4 comes before E26-T3 |
| [E23 Local cluster](epics/E23.md) | E23-T1, E23-T2 | Now. Docker Desktop's Kubernetes is running |
| [E24 The live path](epics/E24.md) | E24-T1 … E24-T16 | The local cluster is up. E8-T3 stays blocked on a real GPU |
| [E25 The binary by itself](epics/E25.md) | E25-T1 … E25-T8 | Before E24-T9. E25-T4, T7, and T8 came from using it |
| [E26 Mac app](epics/E26.md) | E26-T1 … E26-T3 | E24-T9 is done |
| [E27 Identity](epics/E27.md) | E27-T1 … E27-T5 | Local accounts first. E27-T1 and E27-T3 come before anything but a port-forward reaches the API |
| [E28 A real GPU](epics/E28.md) | E28-T1 … E28-T5 | E27-T3 is done. The day on DigitalOcean waits for the owner |
| [E29 The workbench's server](epics/E29.md) | E29-T1 … E29-T6 | What the workbench needs from the controller. The workbench waits for ST-UI |
