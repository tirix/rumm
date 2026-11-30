# Task: prove `poc1` with Rumm, verify it with metamath-exe

You are proving the Metamath theorem `poc1` of [poc1.mm](poc1.mm), on top of set.mm:

```
poc1.1 $e |- ( ph -> ps ) $.
poc1.2 $e |- ( ps -> ch ) $.
poc1.3 $e |- ( ch -> th ) $.
poc1   $p |- ( ph -> ( th /\ ps ) ) $= ? $.
```

Done means: [poc1.rmm](poc1.rmm) holds a complete proof and `./prover.py check poc1.rmm` ends
with `== OK`. Report a proof only when it passes this check.

Work from this folder and only through `./prover.py`. Don't edit `poc1.mm` or `prover.py`, and
don't read set.mm directly: it is 50 MB. Use `lemma` and `search` instead.

## 0. Check the setup

```bash
./prover.py doctor
```

It must print `ok`. If it complains about `SETMM`, `RUMM` or `METAMATH`, stop and ask the user to
set it (see README.md). Don't look for the files yourself.

## 1. Look at the goal and pick lemmas

```bash
./prover.py lemma syl                       # a set.mm statement, its hypotheses in order
./prover.py search '( ph -> ( ps -> ch ) )' # set.mm assertions containing this text
```

Search for the *shape* of the goal or a subgoal, with set.mm's variable names (`ph ps ch th ta`,
...). The names of the theorem you prove don't need to match: `apply` unifies.

## 2. Build the proof step by step

```bash
./prover.py init poc1                       # state: h1 h2 h3 (hypotheses), qed (goal)
./prover.py apply qed '{ apply ~syl ? ? }'  # e.g. cite syl; its two hypotheses become open goals
./prover.py apply s1 '!'                    # close s1 with a hypothesis
./prover.py show                            # current state
./prover.py undo                            # back one apply
```

After each `apply` you get the worksheet, one step per line: `label:hyps:ref expr`, with `?` as
the ref of an open goal. Then comes `OPEN: <goals> | UNBOUND: <metavariables>`. Keep going until
it prints `PROVED`. A failed `apply` prints `FAILED (<kind>): <message>` and keeps the state as it
was. Try something else.

The server starts by itself on the first `apply` (~3 s) and then answers at once. Run
`./prover.py stop` when you are done.

### Tactics

| Tactic | Effect |
|---|---|
| `?` | leave the goal open |
| `!` | close the goal with a hypothesis (h1, h2, ...), binding metavariables |
| `{ apply ~thm T1 T2 ... }` | cite `thm`; prove its hypotheses with T1, T2, ... in the order `lemma` lists them |
| `{ apply ~syl ? ? with ~wps $ ( ps /\ ch ) $ }` | also fix a variable of `thm` the goal doesn't determine (`~wps` = wff `ps`, `~cA` = class `A`, `~vx` = setvar `x`) |
| `{ try T1 T2 ... }` | the first of T1, T2, ... that succeeds |

The number of tactics after `~thm` must be the number of its hypotheses: `lemma` tells you. `?`
and `!` are written bare: `{ ? }` is a parse error. The full language is in `../../../rumm.md`.

### Metavariables

A variable of the cited theorem that the goal doesn't determine becomes a metavariable: `&W1` for
a wff, `&C1` for a class, `&S1` for a setvar. It is bound later, by a `!` or an `apply` whose
statement fixes it, and the binding is applied to every step. The proof is complete only when
there are no open goals and no unbound metavariables, which is when `PROVED` is printed.

On a goal with a metavariable, `!` takes the first hypothesis that unifies with it, trying
h1, h2, ... in order. It does not come back to try another. If that pick is wrong, prove a sibling
goal first so the metavariable is already bound, or fix it with `with`.

## 3. Write the proof and check it

```bash
./prover.py tactic                          # once PROVED: prints `proof ~poc1 { ... }`
```

Put that line in `poc1.rmm` in place of `proof ~poc1 ?`, then:

```bash
./prover.py check poc1.rmm
./prover.py stop
```

`check` runs rumm on the file and prints the compressed proof (`$= ( ... ) ... $.`). It then
verifies that proof with metamath-exe against set.mm. It ends with `== OK` (exit 0) or
`== NOT OK` (exit 1). The verified proof is saved to `.work/poc1.proof`.

## 4. Report

Give the tactic, the compressed proof, the `check` verdict, and the steps you took, in a few
lines.
