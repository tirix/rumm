# agentic-poc: an AI agent proves a Metamath theorem with Rumm

This is a proof of concept: a coding agent (Claude Code, or any agent that reads `AGENTS.md`)
proves a theorem that set.mm doesn't have. It builds the proof one tactic at a time with Rumm and
has metamath-exe verify it. The agent gets no help beyond what this folder contains.

The theorem, in [poc1.mm](poc1.mm):

```
poc1.1 $e |- ( ph -> ps ) $.
poc1.2 $e |- ( ps -> ch ) $.
poc1.3 $e |- ( ch -> th ) $.
poc1   $p |- ( ph -> ( th /\ ps ) ) $= ? $.
```

It's easy on purpose. The point is the loop, not the theorem: the agent looks up lemmas, applies a
tactic and reads back the open goals, and it does this until the proof is complete. Then it hands
the result to an independent checker.

## What's in the folder

| File | For | What |
|---|---|---|
| `README.md` | you | this file |
| `AGENTS.md` | the agent | the task, the tools, the loop, what "done" means |
| `CLAUDE.md` | Claude Code | imports `AGENTS.md` (Claude Code reads `CLAUDE.md`, other agents `AGENTS.md`) |
| `poc1.mm` | both | the theorem to prove, appended to set.mm at run time |
| `poc1.rmm` | both | the Rumm proof file: `proof ~poc1 ?` until the agent completes it |
| `prover.py` | the agent | the only tool the agent uses (see below) |
| `.work/` | — | created at run time: the database, the server's pipe, the proof state (git-ignored) |

`prover.py` keeps one `rumm serve` running in the background, so set.mm is loaded once and each
step answers at once. It also stores the proof state between steps. Its commands:

| Command | Does |
|---|---|
| `doctor` | checks the three tools below |
| `init <label>` | starts a proof: hypotheses `h1 h2 ...`, goal `qed` |
| `apply <goal> '<tactic>'` | one step (the server starts by itself on the first one); prints the open goals |
| `show`, `undo` | the current state; back one step |
| `tactic` | the finished state as a single Rumm tactic, for `poc1.rmm` |
| `lemma <label>`, `search '<text>'` | look up set.mm without reading it whole |
| `check <file.rmm>` | runs rumm on the file, then verifies the proof with metamath-exe |
| `start`, `stop` | the background server |

## Setup

You need three things. `prover.py` finds them through environment variables:

| Variable | What | Default |
|---|---|---|
| `SETMM` | path to [set.mm](https://github.com/metamath/set.mm) | required |
| `RUMM` | the rumm binary | `target/debug/rumm` of this repository |
| `METAMATH` | the [metamath-exe](https://github.com/metamath/metamath-exe) binary | `metamath` on `PATH` |

You also need Python 3 and a Unix shell (macOS or Linux), since `prover.py` uses a named pipe.

```bash
cargo build                                  # in the rumm repository, builds target/debug/rumm
export SETMM=/path/to/set.mm
export METAMATH=/path/to/metamath            # if it's not on PATH
cd rumm/examples/agentic-poc
./prover.py doctor                           # must end with: ok
```

Set the variables in the shell you start the agent from, so the agent inherits them.

## Running it with an agent

Start the agent in this folder, so it picks up `CLAUDE.md` / `AGENTS.md`:

```bash
cd rumm/examples/agentic-poc
claude
```

Then ask:

> Prove poc1 following AGENTS.md.

That's all the prompt the agent needs.

### Example (Claude Code)

What a run looks like. The agent's commands are shown, and the output is shortened:

```
$ ./prover.py doctor
... ok
$ ./prover.py lemma jca
  hyp 1  jca.1 $e |- ( ph -> ps )
  hyp 2  jca.2 $e |- ( ph -> ch )
  jca $p |- ( ph -> ( ps /\ ch ) )
$ ./prover.py init poc1
...
qed::? |- ( ph -> ( th /\ ps ) )
OPEN: qed | UNBOUND: none
$ ./prover.py apply qed '{ apply ~jca ? ? }'
s1::? |- ( ph -> th )
s2::? |- ( ph -> ps )
qed:s1,s2:jca |- ( ph -> ( th /\ ps ) )
OPEN: s1, s2 | UNBOUND: none
$ ./prover.py apply s2 '!'
OPEN: s1 | UNBOUND: none
$ ./prover.py apply s1 '{ apply ~3syl ! ! ! }'
s1:1,2,3:3syl |- ( ph -> th )
qed:s1,1:jca |- ( ph -> ( th /\ ps ) )
OPEN: none | UNBOUND: none
PROVED
$ ./prover.py tactic
proof ~poc1 { apply ~jca { apply ~3syl ! ! ! } ! }
  (the agent puts this line in poc1.rmm)
$ ./prover.py check poc1.rmm
poc1: proof found  $= ( 3syl jca ) ADBABCDEFGHEI $.
poc1: VERIFIED
== OK: 1 verified, 0 rejected, 0 without proof
```

## What to expect

- The run takes a few minutes, mostly the agent thinking. Each `apply` takes well under a
  second once the server is up, and `check` takes about 5 s.
- At the end, `poc1.rmm` holds the agent's proof. `./prover.py check poc1.rmm` ending with
  `== OK` is the verdict: metamath-exe has checked the proof against set.mm. Run it yourself
  rather than taking the agent's word for it.
- The agent may find a different proof: another lemma, more steps. Any proof that `check`
  accepts is correct.
- The verified compressed proof is in `.work/poc1.proof`. `poc1.mm` keeps `$= ? $.`.

To run it again from scratch:

```bash
./prover.py stop; rm -rf .work
git checkout poc1.rmm
```

## Trying another theorem

Write it in a `.mm` file like `poc1.mm` (set.mm's variables and syntax, `$= ? $.`). Point
`THEOREMS` at that file, give the agent the label, and give it an `.rmm` file to complete.
`AGENTS.md` names poc1, so tell the agent which label to use instead.

## Troubleshooting

| Symptom | Fix |
|---|---|
| `SETMM is not set` / `RUMM=...: not found` / `METAMATH=...: not found` | set the variable, then rerun `./prover.py doctor` |
| `the server stopped (database failed to load?)` | `SETMM` isn't a valid set.mm, or `poc1.mm` was edited into a broken state |
| an old proof state or server left behind | `./prover.py stop; rm -rf .work` |
