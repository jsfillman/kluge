# Language

One grammar. A command, a `*.kluge` file, and a `Klugefile` are the same phrases. The long form reads as a sentence. The short form is a unique prefix.

```bash
kluge run train.py on 8 h100 across 4 for 6 hours into results
kluge r train.py o 8 h100 a 4 f 6h i results
```

Both submit the same run. Kluge prints the resolved sentence in full words before it submits, so a file of single letters is never the thing a person has to read later.

## Verbs

Each verb owns its first letter. A new verb has to take a free letter or it does not ship. That is what keeps one-letter forms stable.

| Letters | Verb | Meaning |
| --- | --- | --- |
| `r` | `run` | Submit a run |
| `s` | `status` | List runs, or show one |
| `l` | `logs` | Show or follow output |
| `c` | `cancel` | End a run |
| `w` | `watch` | Attach the status TUI. `q` closes the view and leaves the jobs running |
| `e` | `explain` | Why a run is waiting, or why it stopped |
| `d` | `debug` | Resubmit on one GPU, one machine, and say what was rewritten |
| `a` | `attach` | Shell in the run's pod. The shell dies with the pod |

`ssh` is a whole-word synonym of `attach`. `stop` is a whole-word synonym of `cancel`. Synonyms are not in the prefix tree. `s` and `st` are `status`. `sto` matches nothing, and the error offers `status` and `cancel`.

Free first letters for later verbs: `b f g h i j k m n o p q t u v x y z`.

## Phrases

Phrases have their own prefix tree. `a` is `attach` after `kluge`, and `across` after `run`.

| Letters | Phrase | Sets |
| --- | --- | --- |
| `r` | `run` | The command and its arguments |
| `o` | `on` | GPUs on one machine: a count and a type. `on h100` means one GPU |
| `a` | `across` | How many machines |
| `f` | `for` | Wall time. `6h`, `90m`, and `6 hours` are the same value |
| `u` | `use` | Container image |
| `n` | `name` | Run name |
| `i` | `into` | Output directory |
| `w` | `with` | One `KEY=VAL`. Repeatable in a layer. A later layer that sets `with` replaces the earlier pairs |
| `t` | `team` | The account that is charged. Slurm's account maps here |
| `d` | `dir` | Working directory on the shared filesystem |
| `g` | `group` | The groups that can read the run. One or more. With none, the run is private. See [identity](identity.md) |
| `p` | `project` | The work a priority window may bump. Not the billing account. See [queue](queue.md) |

`from` is a whole-word synonym of `use`. `as` is a whole-word synonym of `name`. `f` stays `for`.

There is no second phrase for "GPUs per node." `on 8 h100` is one machine. `across 4` is four of those machines. A request for `on 32 h100` on machines that have eight GPUs is a check failure, not a silent reinterpretation. See [checks](checks.md).

Leading dashes are ignored on a phrase name, so `--on`, `-on`, `on`, and `o` match the same way. There is no separate short-flag alphabet.

A typed command with arguments is one quoted word: `kluge run 'python -u train.py --lr 3' on 1 h100 for 1h`. Without the quotes the word after the command has to be a phrase. A word that is not one is refused. A dashed abbreviation there, such as `-u` or `-n`, is refused too, because it is nearly always the program's own flag: `python -u train.py` would otherwise run `python` in an image called `train.py`. Both refusals print the quoted command. A whole name with dashes, such as `--on`, is still a phrase there. So is an abbreviation later in the sentence, and one after a `*.kluge` or `*.sbatch` file, which has no arguments.

Free first letters for later phrases: `b e h j k l m q v x y z`.

## Where a value comes from

Later layers win.

1. `Klugefile` at the repo root, the project defaults.
2. A `*.kluge` file named on the command.
3. Phrases typed after `kluge run`.

The `Klugefile` is the one in the directory `kluge` is run from, or else the nearest one in a directory above it. A project keeps it at the repo root, so a command typed anywhere in the repo finds it.

A `*.sbatch` file is layer 2, as a `*.kluge` file is. Its headers are its phrases. The `Klugefile` supplies what the headers do not say, which is at least the image, and phrases typed after the file name override both. A header that asks for GPUs without a type, such as `--gres=gpu:4`, keeps the type the `Klugefile` names.

When the command overrides the file, the submit output says which phrase moved. A phrase set twice in the same layer is an error that quotes both places.

A `Klugefile`:

```text
use registry.example.com/train:latest
on h100
for 6 hours
team kernel-search
dir /scratch/kernel-search
```

A run file, `ablation.kluge`:

```text
name ablation-17
on 8 h100
across 4
for 6 hours
into results
with NCCL_DEBUG=INFO
run torchrun train.py --epochs 10
```

`kluge run ablation.kluge` reads it. `kluge run train.py on 8 h100` is a command whose `run` phrase is `train.py`. Extra phrases on that command line add to it.

`#` starts a comment. Blank lines are ignored. A one-line `run` is the argv of the container. Kluge does not wrap that line in a shell.

**Quotes in a one-line `run`.** The line is split into words at spaces, and quotes keep a word together, as they do in a shell: `run sh -c "echo a; echo b"` is three words. Between single quotes everything is itself. Between double quotes a backslash escapes `"` and `\`. Outside quotes it escapes the next character. Nothing else is special: `$HOME` and `*` are passed as they are, because there is no shell. A `#` between quotes is not a comment. A quote that is not closed is `parse.run`. The printed sentence quotes the words that need it, so it reads back as the same run.

A block-quoted `run` is a script. Triple quotes open it, and a line that is only `"""` closes it. Inside the block, `#` is script text and blank lines are kept. The file is not TOML and not YAML. The quotes are only the script delimiter.

```text
name train
on 8 h100
across 4
for 6 hours

run """
module load cuda
source ~/env.sh
torchrun --nnodes=4 train.py
"""
```

The container command is `bash --noprofile --norc /kluge/script`, and the block is that file. A missing close quote is a parse error. An `#SBATCH` body is the same kind of script: the known headers become phrases, and the body is not split into argv.

## `#SBATCH`

`kluge run job.sbatch` is a reader. It understands:

- job name
- nodes
- GPUs, whether written as `--gpus`, `--gpus-per-node`, or `--gres=gpu:`
- CPUs
- memory
- time
- account, mapped to `team`
- output, mapped to the stdout file
- error, mapped to the stderr file
- chdir, mapped to `dir`
- `signal=B:<sig>@<seconds>`
- `export=NONE`, and `export=` followed by a comma-separated name list

The script body becomes a block-quoted `run`. Any other `#SBATCH` directive refuses the submit, quotes the line, and prints the sentence it had understood so far. Arrays, dependencies, and `--export=ALL` are in that refused set. `--export=ALL` explains that the container starts clean.

## Abbreviations beyond the grammar

GPU types and run names use the same prefix rule.

- `kluge status ab` selects the single run whose name starts with `ab`. Two matches is an error that lists them.
- `on 8 h` selects `h100` when that is the only type on the reserved pool. Two types that share the prefix is an error that lists both.

## Completion

`kluge completion install` writes `~/.kluge/completion.bash`, `~/.kluge/completion.zsh`, and `~/.kluge/completion.fish`. The completer is the Kluge binary, so the grammar and the cluster cannot drift apart from a hand-written script.

- After `kluge`, the verbs.
- After `run`, local scripts, `*.kluge`, `*.sbatch`, and `Klugefile` phrases.
- After `on`, counts, then GPU types reported by the cluster.
- After `across`, machine counts that fit the reserved pool.
- After `for`, `30m`, `6h`, `6 hours`.
- After `name`, `logs`, `cancel`, `attach`, and `explain`, the caller's run names.
- Inside a `*.kluge` file or a `Klugefile`, the same phrase names and values.

## Output and the TUI

`kluge run` submits, prints the resolved sentence and the run as `train #42`, and streams logs. When another run with that name is still pending or running, the next line says so: `train #41 has not finished`. `kluge logs 42` is that run. `kluge logs train` is the latest run named `train`. See [cluster](cluster.md) "Numbers". Ctrl-C stops the stream. The job keeps running.

The stream is a poll. Once a second the CLI reads the run's state and its whole log, and prints the part of the log it has not printed yet. It returns when the run is `succeeded`, `failed`, or `cancelled`, or is not in the list. A run that is waiting for capacity keeps the stream open. An API that does not answer ends it, and the last line says that the run may still be going. Ctrl-C ends the stream within a second and sends no cancel. `kluge logs NAME` is one read.

**Exit code.** When the stream ends with the run, `kluge run` exits 0 if it succeeded. If it failed, the code is the run's own: the command's exit code, from the machine that failed first when there are several. It is 1 when there is no such code, as when the wall time ran out, when the run was cancelled, when it is gone from the list, and when the API stopped answering. Ctrl-C exits 0, because it only leaves the stream. With `--json`, 0 means submitted.

`kluge status` with no name prints a table: number, name, state, GPUs, age. A run Kluge did not number shows `-`. `kluge status 42` prints one run. `kluge status NAME` prints every run with that name. `kluge watch` is the TUI over the same information: name, state, GPUs, age, and one line of why a run is waiting. `q` detaches the view.

## Menu bar

`kluge menu` is an exact word, like `completion`. It is not in the prefix tree, so `m` stays free.

The menu is the screen from the view model: status rows, the selected run's explain line, and that run's output file names. It is not a second control path. It has no item that submits, cancels, syncs, or attaches.

- The first line is the title: `kluge` and the number of runs, as in `kluge 2`.
- Each status row is an item. A selected row is marked with `*`.
- When the screen has one row, that row starts selected. Otherwise nothing is selected until a row is chosen.
- Under the selected row, the menu shows the explain line and then each output file name.
- Choosing a row only changes the selection.

`kluge menu` with no screen prints `kluge 0`. `kluge menu --screen FILE` reads the view-model JSON and prints the menu. The macOS status item uses that text: the first line is the menu-bar title, and each following line is an item. Opening the item does not change a run. The shell around it is in [desktop](desktop.md). A screenshot of that item on a Mac is what closes E10-T3. Building the shell does not.

`kluge login` is an exact word too. It keeps the caller's token. See [identity](identity.md).

`kluge debug train.py` is `run` rewritten to `on 1 <type> across 1`, keeping the image and the command. It prints the rewrite.

`--dry-run` resolves and checks, then does not submit. `--json` prints the spec and any diagnostics as data: one JSON object with `spec` and `diagnostics`, and `name` and `number` when the run was submitted. `spec` is `null` when the sentence does not resolve. With `--json`, `kluge run` returns after the submit and does not stream. Human output stays the sentence.

## Matching rules

1. A token is compared to canonical names in that position.
2. One name with that prefix wins. `c`, `ca`, and `cancel` are `cancel`.
3. Two names with that prefix is an error that lists the names. The command does not run.
4. A whole-word synonym matches only when the token is complete.
5. Edit distance is used only in the error text ("did you mean"), never to pick a meaning and continue.
