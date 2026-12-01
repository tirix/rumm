# rumm serve: the JSON-lines protocol

```
rumm serve --db <file.mm> [--trace] [--max-depth N]
```

`rumm serve` loads a Metamath database once, then reads requests from stdin, one JSON object
per line, until end of input. For each request it writes one JSON object on a line of stdout and
flushes it. Blank lines are ignored. Responses come in the order of the requests and carry the
request's `id`.

Only responses are written to stdout. The trace of the proof search is off unless `--trace` is
given, in which case it goes to stderr. Loading progress is not printed. The batch mode
(`rumm file.rmm`) is not affected by any of this.

The server keeps no state between requests other than the loaded database. Each request parses
its library again, and nothing it defines (tactics, proofs) is visible to later requests.

## Requests

Every request is an object with a `method` field and an optional `id`. The `id` can be any JSON
value and is copied into the response (`null` if it was absent).

### ping

`{"id": 1, "method": "ping"}` returns `{"id": 1, "ok": true, "loads": 1}`. `loads` is the number
of times the process has loaded the database, which stays at 1 however many requests are served.

### prove

```
{"id": <any>, "method": "prove",
 "library": "<path to a .rmm file>"   // or "library_text": "<.rmm text>", exactly one of the two
 "theorem": "<label, without ~>",
 "tactic": "<optional tactics expression, e.g. { apply ~ax-mp ! ! }>",
 "max_depth": <optional non-negative integer>}
```

- The library contains `tactics` definitions, and may contain `proof` lines. Its `load` line is
  ignored, with a warning, since the server always uses its own database.
- `tactic` is the tactics expression to run on the theorem. If it is missing, the library's
  `proof ~theorem` line is used.
- `max_depth` overrides the nesting limit of tactics (100 by default, or the value of
  `--max-depth`). A tactics that goes deeper fails like any other.
- The optional boolean fields `cite_later`, `fill_setvars` and `adopt_dv` correspond to the
  command-line options of the same names (see `rumm.md`). They are false by default.

### Responses

```
{"id": ..., "ok": true|false,
 "proof": {"theorem": "<label>",
           "steps": [{"label": "...", "hyps": ["..."], "ref": "<label>", "expr": "|- ..."}],
           "dv": [["x", "ph"], ...]}  | null,
 "error": {"kind": "...", "message": "..."} | null,
 "warnings": ["..."]}
```

`steps` is an mmj2 `.mmp` worksheet in structured form. Each step comes after the steps it cites.

- The theorem's hypotheses come first, labelled `h1`, `h2`, ..., with the `$e` label as `ref` and
  no `hyps`.
- The other steps are labelled `s1`, `s2`, ..., except the last one, the conclusion, which is
  `qed`. Their `ref` is the axiom or theorem they cite.
- `hyps` lists the cited steps in order. A derived step is given by its label (`s3`), a hypothesis
  step by its number (`"1"` for `h1`), as `.mmp` syntax requires.
- `expr` is the statement including its typecode (`|- ...`).
- `dv` lists the `$d` conditions the proof needs, one pair of variables per entry.

To get a worksheet that `verify-mmp` accepts as is, print a
`$( <MM> <PROOF_ASST> THEOREM=<theorem>  LOC_AFTER=? ` header, then the `$d` lines, then each step
as `<label>:<hyps separated by commas>:<ref> <expr>`.

A failed request has `"ok": false` and `"proof": null`, and the server keeps running. The
`error.kind` is one of:

| kind | meaning |
|---|---|
| `invalid-json`, `invalid-request` | the line is not JSON, not an object, or a field has the wrong type |
| `missing-field` | `method`, `theorem`, or both `library` and `library_text` are missing |
| `unknown-method` | `method` is not `ping`, `prove` or `apply` |
| `library-file`, `library-parse`, `tactic-parse` | the library can't be read or parsed, or the tactic can't be parsed |
| `unknown-theorem`, `no-proof` | the label is not in the database, or there is no `tactic` and no `proof` line for it in the library |
| `export` | the finished proof can't be written out (a citation lacks the substitution for one of its variables) |
| `panic` | rumm panicked while handling the request. This is a bug; the server catches it and keeps running |
| a tactics error, in kebab-case | the tactics failed: `no-match-found`, `depth-limit-exceeded`, `distinct-variable`, `cited-after-goal`, `unresolved-metavariables`, `open-goals`, ... `message` is the error as rumm prints it |

## The stepwise request: apply

`apply` takes a proof state, one of its open goals and a tactics, and returns the new state. The
caller owns the state and sends all of it with each request. We chose JSON for the state rather
than `.mmp` text, which would need a worksheet parser in rumm and tie it to one editor, or MMX's
internal format.

```
{"id": <any>, "method": "apply",
 "state": {"theorem": "<label>" | null,
           "steps": [{"label": "h1", "expr": "|- ( ph -> ps )", "ref": "sylex.1", "hyps": []},
                     {"label": "s1", "expr": "|- ( ph -> &W1 )", "ref": null, "hyps": []},
                     {"label": "qed", "expr": "|- ( ph -> ch )", "ref": "syl", "hyps": ["s1", "s2"]}],
           "dv": [["x", "ph"]]},
 "goal": "<label of an open step>",
 "tactic": "<tactics expression, e.g. { apply ~syl ? ? }>",
 "library": "<path>" | "library_text": "<.rmm text>"   // optional: tactics definitions
 "max_depth": <optional>}
```

It also accepts the `cite_later`, `fill_setvars` and `adopt_dv` fields of `prove`, and
`work_var_types` (see below).

### The state

`theorem` is the database theorem being proved. It determines what may be cited (only statements
before it) and which `$d` conditions are declared. With `null`, the state proves a new theorem: it
may cite any statement, and its `$d` conditions are whatever the steps need.

Each step is one of:

- a hypothesis, labelled `h1`, `h2`, ...: `ref` is the label of its `$e`, and `hyps` is empty. For
  a database theorem it must be one of the theorem's own hypotheses, with the same expression; for
  `null`, any label is accepted.
- an open goal: `ref` is `null` and `hyps` is empty. An open goal left by `{ decide ... }` also has
  a `"deciders"` list, which rumm sets and preserves.
- a proved step: `ref` is the axiom or theorem it cites, and `hyps` the steps it uses as that
  statement's hypotheses, in order. As in `prove`, a step is given by its label and a hypothesis
  by its number (`"1"`).

`expr` is the full statement with its typecode. Metavariables are written `&W1` (wff), `&C1`
(class), `&S1` (setvar), and so on, the letter being derived from the database as described in
`rumm.md`. The same name in different steps is the same metavariable. A request may give its own
letter table instead, as in `"work_var_types": {"W": "wff", "X": "class"}` (like MMX's
`workVarTypes()`). Metavariables are never declared in the database.

Steps may be in any order. rumm checks the state before using it: a step that does not follow
from its `ref` and `hyps`, a `ref` that is not in the database, or a `$d` the theorem does not
declare is reported as an error naming the step. Local theorems are not supported as `ref`.

### The response

```
{"id": ..., "ok": true|false,
 "produced": ["s1", "s2"],   // steps added by the tactics
 "updated": ["qed"],         // existing steps that changed: the goal, and steps where a metavariable got bound
 "removed": [],              // the goal, if a hypothesis alone proved it (see below)
 "state": {...},             // the new state; on an error, the state as it was sent
 "open": [{"label": "s1", "expr": "|- ( ph -> &W1 )", "deciders": null | ["names"]}, ...],
 "unbound": ["&W1"],         // metavariables still present in the state
 "proved": false,            // true when no open goal and no metavariable is left
 "error": null | {"kind": "...", "message": "..."},
 "warnings": [...]}
```

### How the tactics is applied

The tactics runs on the goal's expression, with the hypothesis steps available as hypotheses. The
goal keeps its label and gets the `ref` and `hyps` the tactics found. Any steps it needs are added
before the goal, labelled `s<n>` with the lowest numbers not already in use. Identical steps are
built only once, and steps that were already proved are not proved again.

`?` and `{ decide <names> }` leave their goal open (as a new open step, tagged with the names for
`decide`). Any other failure fails its branch, so `try`, `match` and `find` move on to the next
alternative. If the whole tactics fails, the request returns `"ok": false` with an `error`, an
empty `produced`, and the state unchanged. A tactics that gets partway is kept as far as it got:
`tactics half () { apply ~syl ? ? }` adds the `syl` step and two open goals.

If `{ use name }` passes fewer arguments than `name` takes, each missing tactics parameter (`@T`)
acts as `?`. So `{ use definition }` returns the same state as `{ use definition ? ? ? }`, and a
parameter the tactics never reaches has no effect. This only applies to `apply`: in `prove`, a
missing parameter fails where it is used. Passing too many arguments is an error in both.

When a cited statement has a variable the goal doesn't determine, it is replaced by a new
metavariable, numbered after every `&W<n>` (for that letter) in the state, the tactics and the
library. `apply` and `!` can bind the goal's metavariables, and the binding is applied to every
step of the new state, so `( ph -> &W1 )` and `( &W1 -> ch )` stay consistent. A metavariable in
a `match` or `find` pattern only exists within its branch: a library's `&W1` there is not the
`&W1` of the state.

The `dv` of the new state is the `dv` of the request plus the pairs the new steps need. For a
database theorem these must be declared, or the request fails with `distinct-variable` (unless
`adopt_dv` is set, in which case they are added). For `"theorem": null` they are returned for the
caller to declare. A pair involving a metavariable is checked when the metavariable gets bound: the
`apply` whose subproof binds it fails with `distinct-variable` if the pair is violated, so `try`
can move on.

A goal that a hypothesis proves on its own (`!` as the whole tactics) does not become a step. It
is removed, and the steps that cited it cite the hypothesis instead (see `removed` and `updated`).
If nothing cites the goal, the request fails with `goal-is-a-hypothesis`.

`unbound` lists the metavariables left in the state, whether or not there are open goals. A state
with no open goals but some metavariables left is a normal result with `"proved": false`; it is up
to the caller to bind them. `"proved": true` means the state is a complete proof.

Besides the error kinds of `prove`, `apply` can fail with `unknown-goal`, `goal-not-open`,
`invalid-state`, `invalid-expression`, `invalid-work-var-types`, `unknown-ref`,
`goal-is-a-hypothesis` and `step-mismatch` (the tactics proved something other than the goal,
which points to a bug in a library tactics).

### Example

The state of `sylex`, then an `!` that binds `&W1`:

```
> {"id":1,"method":"apply","state":{"theorem":"sylex","steps":[{"label":"h1","expr":"|- ( ph -> ps )","ref":"sylex.1","hyps":[]},{"label":"h2","expr":"|- ( ps -> ch )","ref":"sylex.2","hyps":[]},{"label":"qed","expr":"|- ( ph -> ch )","ref":null,"hyps":[]}],"dv":[]},"goal":"qed","tactic":"{ apply ~syl ? ? }"}
< {"id":1,"ok":true,"produced":["s1","s2"],"updated":["qed"],"removed":[],"open":[{"label":"s1","expr":"|- ( ph -> &W1 )","deciders":null},{"label":"s2","expr":"|- ( &W1 -> ch )","deciders":null}],"proved":false,"state":{...},"error":null,"warnings":[]}
> {"id":2,"method":"apply","state":{...the state above...},"goal":"s1","tactic":"!"}
< {"id":2,"ok":true,"produced":[],"updated":["s2","qed"],"removed":["s1"],"open":[{"label":"s2","expr":"|- ( ps -> ch )","deciders":null}],"proved":false,...}
```

`tests/stepwise.rs` runs this example on `tests/fixtures/step.mm`, along with two complete proofs
on set.mm.

## Trying it by hand

```sh
cd rumm/tests/fixtures
printf '%s\n' \
  '{"id":1,"method":"ping"}' \
  '{"id":2,"method":"prove","library_text":"","theorem":"panics","tactic":"{ apply ~ax-mp ! ! with ~wph $ ph $ }"}' \
  '{"id":3,"method":"nonsense"}' \
  '{"id":4,"method":"ping"}' | cargo run -q -- serve --db mini.mm
```

This prints one object per line (the order of the fields may differ):

```
{"id":1,"loads":1,"ok":true}
{"id":2,"ok":true,"proof":{"theorem":"panics","steps":[{"label":"h1","hyps":[],"ref":"panics.1","expr":"|- ph"},{"label":"h2","hyps":[],"ref":"panics.2","expr":"|- ( ph -> ps )"},{"label":"qed","hyps":["1","2"],"ref":"ax-mp","expr":"|- ps"}],"dv":[]},"error":null,"warnings":[]}
{"id":3,"ok":false,"proof":null,"error":{"kind":"unknown-method","message":"unknown method \"nonsense\""},"warnings":[]}
{"id":4,"loads":1,"ok":true}
```

## Using rumm as a library

Load a database with `rumm::Engine::load(path)`, then call
`Engine::prove(&ProveRequest, Option<TraceSink>) -> ProveOutcome` or
`Engine::apply(&rumm::stepwise::ApplyRequest, Option<TraceSink>) -> ApplyOutcome`.
`rumm::serve::serve(&mut engine, reader, writer, trace)` runs this protocol over any reader and
writer. The library itself never prints anything.
