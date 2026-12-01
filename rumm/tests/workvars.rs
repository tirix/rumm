//! Work variables (epic 0601): search tactics which drop what a failed branch bound, `$d` over
//! work variables, leftover work variables as a result, pattern variables per activation.
//! Stepwise requests over the small fixtures of `tests/fixtures`.

use rumm::serve::handle_line;
use rumm::Engine;
use serde_json::{json, Value};
use std::path::Path;

fn fixture(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("fixtures").join(name).to_string_lossy().into_owned()
}

struct Session {
    engine: Engine,
}

impl Session {
    fn on(db: &str) -> Session {
        Session { engine: Engine::load(&fixture(db)).unwrap() }
    }

    fn apply_with(&mut self, state: &Value, goal: &str, tactic: &str, library: &str) -> Value {
        let request = json!({ "id": 1, "method": "apply", "library_text": library, "state": state, "goal": goal, "tactic": tactic });
        serde_json::from_str(&handle_line(&mut self.engine, &request.to_string(), None)).unwrap()
    }

    fn apply(&mut self, state: &Value, goal: &str, tactic: &str) -> Value {
        self.apply_with(state, goal, tactic, "")
    }
}

fn step(label: &str, expr: &str, reference: Option<&str>, hyps: &[&str]) -> Value {
    json!({ "label": label, "expr": expr, "ref": reference, "hyps": hyps })
}

fn ok(response: &Value) -> &Value {
    assert_eq!(response["ok"], json!(true), "{}", response);
    response
}

fn step_of<'a>(state: &'a Value, label: &str) -> &'a Value {
    state["steps"].as_array().unwrap().iter().find(|s| s["label"] == json!(label)).unwrap_or_else(|| panic!("no step {} in {}", label, state))
}

fn exprs(open: &Value) -> Vec<String> {
    open.as_array().unwrap().iter().map(|g| g["expr"].as_str().unwrap().to_string()).collect()
}

/// A `try` whose first branch binds a work variable it made, then fails, leaves nothing to the
/// second: the second branch's fresh work variable is unbound, and named as the first fresh one
/// of the run (`&W1`).
#[test]
fn a_failed_try_branch_leaves_no_binding_and_no_fresh_number() {
    let mut session = Session::on("step.mm");
    let state = json!({ "theorem": null, "dv": [], "steps": [step("qed", "|- ( ph -> ch )", None, &[])] });
    // `syl`'s `ps` is fresh; `id` binds it to `ph` in the first branch, which then fails on `!`.
    let r = session.apply(&state, "qed", "{ try { apply ~syl { apply ~id } ! } { apply ~syl ? ? } }");
    ok(&r);
    assert_eq!(exprs(&r["open"]), ["|- ( ph -> &W1 )", "|- ( &W1 -> ch )"], "{}", r);
}

/// `find` drops what a candidate bound when the candidate fails. The first candidate, `c1`, binds
/// the goal's `&W1` to `( ps -> ps )` while proving its second hypothesis, and fails on its first;
/// the second, `k2`, then proves the goal with `id`, which needs `&W1` unbound.
#[test]
fn a_failed_find_candidate_leaves_no_binding_to_the_next() {
    let mut session = Session::on("findleak.mm");
    let state = json!({ "theorem": null, "dv": [], "steps": [step("qed", "|- ( &W1 -> ps )", None, &[])] });
    let r = session.apply(&state, "qed", "{ find { apply ~k2 } goal { apply ~id } }");
    ok(&r);
    assert_eq!(step_of(&r["state"], "qed")["ref"], json!("id"), "{}", r);
    assert_eq!(step_of(&r["state"], "qed")["expr"], json!("|- ( ps -> ps )"), "{}", r);
    assert_eq!(r["proved"], json!(true), "{}", r);
}

/// A `$d` pair of a citation which holds a work variable is decided once the variable is bound:
/// `ax-5` (`$d x ph`) is cited with its `ph` a work variable, which `ax-1` then binds to
/// `x = y`. The binding is rejected there, so `try` moves on to `ax-5alt` (no `$d`).
#[test]
fn a_distinct_variable_pair_is_checked_when_its_work_variable_is_bound() {
    let mut session = Session::on("dv.mm");
    let state = json!({ "theorem": null, "dv": [], "steps": [step("qed", "|- ( ps -> ( x = y -> A. x x = y ) )", None, &[])] });
    let alone = session.apply(&state, "qed", "{ apply ~ax-mp { apply ~ax-5 } { apply ~ax-1 } }");
    assert_eq!(alone["ok"], json!(false), "{}", alone);
    assert_eq!(alone["error"]["kind"], json!("distinct-variable"), "{}", alone);
    let r = session.apply(
        &state,
        "qed",
        "{ try { apply ~ax-mp { apply ~ax-5 } { apply ~ax-1 } } { apply ~ax-mp { apply ~ax-5alt } { apply ~ax-1 } } }",
    );
    ok(&r);
    let cited: Vec<&Value> = r["state"]["steps"].as_array().unwrap().iter().map(|s| &s["ref"]).collect();
    assert!(cited.contains(&&json!("ax-5alt")) && !cited.contains(&&json!("ax-5")), "{}", r);
}

/// Pattern variables (regression gates from 0601aa): a frame variable of a `match` pattern which
/// nothing has bound is bound to the part of the goal it faces, and is in scope for the arm.
#[test]
fn a_match_pattern_binds_its_frame_variables() {
    let mut session = Session::on("step.mm");
    let state = json!({ "theorem": null, "dv": [], "steps": [step("qed", "|- ( ( ch -> ch ) -> ( ch -> ch ) )", None, &[])] });
    // `ps` is `( ch -> ch )` in the arm: `id` with its `ph` given as `ps` proves the goal.
    let r = session.apply(&state, "qed", "{ match goal $ ( ph -> ps ) $ { apply ~id with ~wph $ ps $ } }");
    ok(&r);
    assert_eq!(step_of(&r["state"], "qed")["ref"], json!("id"), "{}", r);
    assert_eq!(r["proved"], json!(true), "{}", r);
}

/// A library tactic's pattern names are its own: the same tactic written with `&W1`/`&W2` or with
/// `&W8`/`&W9` gives the same state on a goal which holds the state's own `&W1`.
#[test]
fn a_library_pattern_name_is_not_the_states_work_variable() {
    let mut session = Session::on("step.mm");
    let state = json!({ "theorem": "sylex", "dv": [], "steps": [
        step("h1", "|- ( ph -> ps )", Some("sylex.1"), &[]),
        step("h2", "|- ( ps -> ch )", Some("sylex.2"), &[]),
        step("s1", "|- ( ph -> &W1 )", None, &[]),
        step("s2", "|- ( &W1 -> ch )", None, &[]),
        step("qed", "|- ( ph -> ch )", Some("syl"), &["s1", "s2"]),
    ] });
    for goal in ["s1", "s2"] {
        let low = session.apply_with(&state, goal, "{ use t }", "tactics t ( ) { match goal $ ( &W2 -> &W1 ) $ { apply ~a1i ! with ~wph $ &W1 $ } $ ( &W1 -> &W2 ) $ { apply ~id } }");
        let high = session.apply_with(&state, goal, "{ use t }", "tactics t ( ) { match goal $ ( &W9 -> &W8 ) $ { apply ~a1i ! with ~wph $ &W8 $ } $ ( &W8 -> &W9 ) $ { apply ~id } }");
        assert_eq!(low["ok"], high["ok"], "{}\n{}", low, high);
        assert_eq!(low["state"], high["state"], "{}\n{}", low, high);
        assert_eq!(low["open"], high["open"], "{}\n{}", low, high);
    }
}

/// A tactic which calls itself through `use` gets its pattern variables afresh at each depth: the
/// inner `match` is not bound by the outer one's `&W1`.
#[test]
fn a_recursive_use_has_its_own_pattern_variables_at_each_depth() {
    let mut session = Session::on("step.mm");
    let state = json!({ "theorem": "syl3", "dv": [], "steps": [
        step("h1", "|- ( ph -> ps )", Some("syl3.1"), &[]),
        step("h2", "|- ( ps -> ch )", Some("syl3.2"), &[]),
        step("h3", "|- ( ch -> th )", Some("syl3.3"), &[]),
        step("qed", "|- ( ph -> th )", None, &[]),
    ] });
    let library = "tactics chain ( ) { try ! { match goal $ ( &W1 -> &W2 ) $ { apply ~syl ! { use chain } } } }";
    let r = session.apply_with(&state, "qed", "{ use chain }", library);
    ok(&r);
    assert_eq!(r["proved"], json!(true), "{}", r);
}

/// A run adds nothing to the database, and creates as many work variables as it needs with no
/// reparse: twelve fresh wff work variables here, named after the state's `&W8` (0601f).
#[test]
fn work_variables_are_never_declared_in_the_database() {
    let mut session = Session::on("step.mm");
    let sizes = session.engine.database_sizes();
    let state = json!({ "theorem": null, "dv": [], "steps": [
        step("s0", "|- ( &W8 -> &W8 )", None, &[]),
        step("qed", "|- ( ph -> ch )", None, &[]),
    ] });
    let r = session.apply(&state, "qed", "{ apply ~syl { apply ~syl { apply ~syl { apply ~syl ? ? } ? } ? } ? }");
    ok(&r);
    let open = exprs(&r["open"]);
    assert_eq!(open.len(), 6, "{}", r);
    assert!(open.iter().any(|e| e.contains("&W12")), "{}", r);
    assert_eq!(open[0], "|- ( &W8 -> &W8 )", "{}", r);
    // A script run (the `prove` request) adds nothing either.
    let request = json!({ "id": 2, "method": "prove", "library_text": "", "theorem": "sylex", "tactic": "{ apply ~syl ! ! with ~wps $ ps $ }" });
    let proved: Value = serde_json::from_str(&handle_line(&mut session.engine, &request.to_string(), None)).unwrap();
    assert_eq!(proved["ok"], json!(true), "{}", proved);
    assert_eq!(session.engine.database_sizes(), sizes);
    assert_eq!(session.engine.parses(), 1);
}

/// The caller may give the letter table: `&X1` is a class work variable, and is written back
/// as `&X1`. Without it, the letters are the database's (`&C1` is a class on `meta.mm`).
#[test]
fn a_request_may_give_the_letter_table() {
    let mut session = Session::on("meta.mm");
    let state = json!({ "theorem": null, "dv": [], "steps": [step("qed", "|- &X1 = &X1", None, &[])] });
    let request = json!({ "id": 1, "method": "apply", "library_text": "", "state": state, "goal": "qed",
                          "tactic": "{ apply ~eqid }", "work_var_types": { "W": "wff", "X": "class" } });
    let r: Value = serde_json::from_str(&handle_line(&mut session.engine, &request.to_string(), None)).unwrap();
    ok(&r);
    assert_eq!(r["unbound"], json!(["&X1"]), "{}", r);
    assert_eq!(step_of(&r["state"], "qed")["ref"], json!("eqid"), "{}", r);
    // Without the table, `X` is no letter of meta.mm, and `&C1` is a class.
    let r = session.apply(&state, "qed", "{ apply ~eqid }");
    assert_eq!(r["error"]["kind"], json!("invalid-expression"), "{}", r);
    let state = json!({ "theorem": null, "dv": [], "steps": [step("qed", "|- &C1 = &C1", None, &[])] });
    let r = session.apply(&state, "qed", "{ apply ~eqid }");
    ok(&r);
    assert_eq!(r["unbound"], json!(["&C1"]), "{}", r);
}

/// The labels `rumm.mv.*`, which rumm used to reserve, load and prove like any other.
#[test]
fn a_database_using_the_former_metavariable_labels_proves() {
    let mut session = Session::on("reserved.mm");
    let state = json!({ "theorem": "idw", "dv": [], "steps": [step("qed", "|- ( ps -> ps )", None, &[])] });
    let r = session.apply(&state, "qed", "{ match goal $ ( &W1 -> &W1 ) $ { apply ~rumm.mv.ax with ~rumm.mv.W1 $ &W1 $ } }");
    ok(&r);
    assert_eq!(r["proved"], json!(true), "{}", r);
}

/// On set.mm (gated on `RUMM_SETMM`): `&W1` is a wff and `&C1` a class with no table, and a
/// run adds nothing to the database.
#[test]
fn letters_and_sizes_on_setmm() {
    let Ok(setmm) = std::env::var("RUMM_SETMM") else {
        println!("skipped: RUMM_SETMM not set");
        return;
    };
    let mut session = Session { engine: Engine::load(&setmm).unwrap() };
    let sizes = session.engine.database_sizes();
    let state = json!({ "theorem": null, "dv": [], "steps": [step("qed", "|- &C1 = &C1", None, &[])] });
    let r = session.apply(&state, "qed", "{ apply ~eqid }");
    ok(&r);
    assert_eq!(r["unbound"], json!(["&C1"]), "{}", r);
    let state = json!({ "theorem": null, "dv": [], "steps": [step("qed", "|- ( &W1 -> &W1 )", None, &[])] });
    let r = session.apply(&state, "qed", "{ apply ~id }");
    ok(&r);
    assert_eq!(r["unbound"], json!(["&W1"]), "{}", r);
    assert_eq!(session.engine.database_sizes(), sizes);
    assert_eq!(session.engine.parses(), 1);
}

/// `subgoal` passes what its first tactic bound to its second (0601ab): `!` binds `&W1` to `ps`
/// proving the subgoal `( ph -> &W1 )`, so the second tactic's `( &W1 -> ch )` is `( ps -> ch )`,
/// the third hypothesis, not the second (`( th -> ch )`, which an unbound `&W1` would match first).
#[test]
fn a_subgoal_passes_its_bindings_to_the_rest_of_the_proof() {
    let mut session = Session::on("step.mm");
    let state = json!({ "theorem": null, "dv": [], "steps": [
        step("h1", "|- ( ph -> ps )", None, &[]),
        step("h2", "|- ( th -> ch )", None, &[]),
        step("h3", "|- ( ps -> ch )", None, &[]),
        step("qed", "|- ( ph -> ch )", None, &[]),
    ] });
    let r = session.apply(&state, "qed", "{ subgoal ! $ ( ph -> &W1 ) $ { apply ~syl ! ! with ~wps $ &W1 $ } }");
    ok(&r);
    assert_eq!(step_of(&r["state"], "qed")["hyps"], json!(["1", "3"]), "{}", r);
    assert_eq!(r["proved"], json!(true), "{}", r);
}

/// The `apply` request takes `fill_setvars` and `adopt_dv` too (0601ad).
#[test]
fn an_apply_request_may_fill_setvars_and_adopt_dv() {
    let mut session = Session::on("fill.mm");
    let state = json!({ "theorem": "th", "dv": [], "steps": [
        step("h1", "|- ph", Some("th.1"), &[]),
        step("qed", "|- ph", None, &[]),
    ] });
    let tactic = "{ apply ~ax-mp { apply ~ax-gen ! } { apply ~sp } }";
    let r = session.apply(&state, "qed", tactic);
    ok(&r);
    assert_eq!(r["unbound"], json!(["&S1"]), "{}", r);
    let request = json!({ "id": 1, "method": "apply", "library_text": "", "state": state, "goal": "qed", "tactic": tactic, "fill_setvars": true });
    let r: Value = serde_json::from_str(&handle_line(&mut session.engine, &request.to_string(), None)).unwrap();
    ok(&r);
    assert_eq!(r["proved"], json!(true), "{}", r);
    let mut session = Session::on("dv.mm");
    let state = json!({ "theorem": "dvbad", "dv": [], "steps": [step("qed", "|- ( ph -> A. x ph )", None, &[])] });
    assert_eq!(session.apply(&state, "qed", "{ apply ~ax-5 }")["error"]["kind"], json!("distinct-variable"));
    let request = json!({ "id": 1, "method": "apply", "library_text": "", "state": state, "goal": "qed", "tactic": "{ apply ~ax-5 }", "adopt_dv": true });
    let r: Value = serde_json::from_str(&handle_line(&mut session.engine, &request.to_string(), None)).unwrap();
    ok(&r);
    assert_eq!(r["state"]["dv"], json!([["ph", "x"]]), "{}", r);
}

/// `!` binds the goal's work variables to match a subgoal, as it does for a hypothesis: `find`
/// adds the instance of `ax-1` it found as a subgoal, which the goal `( &W1 -> ( ch -> ps ) )`
/// unifies with by binding `&W1` to `ps`.
#[test]
fn the_hypothesis_tactic_binds_work_variables_to_match_a_subgoal() {
    let mut session = Session::on("step.mm");
    let state = json!({ "theorem": null, "dv": [], "steps": [step("qed", "|- ( &W1 -> ( ch -> ps ) )", None, &[])] });
    let r = session.apply(&state, "qed", "{ find ! $ ( ps -> ( ch -> ps ) ) $ ! }");
    ok(&r);
    assert_eq!(step_of(&r["state"], "qed")["ref"], json!("ax-1"), "{}", r);
    assert_eq!(step_of(&r["state"], "qed")["expr"], json!("|- ( ps -> ( ch -> ps ) )"), "{}", r);
    assert_eq!(r["proved"], json!(true), "{}", r);
}
