//! End-to-end tests: run the `rumm` binary on the scripts of `tests/fixtures/`.
//!
//! None of them needs set.mm, except `stock_proofs_on_setmm`, `rummex1_on_setmm` and `sample_proofs_on_setmm`, which run
//! only when the environment variable `RUMM_SETMM` holds the path to a set.mm.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const METAVARIABLE_LABEL_PREFIX: &str = "rumm.mv.";

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("fixtures")
}

/// Run rumm in `dir` (the paths in `load` are relative to the working directory).
fn rumm(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rumm"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("cannot run rumm")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// The outcome of each proof of a run, in order: "Success" or the "Failure..." line.
fn outcomes(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .filter(|l| *l == "Success" || l.starts_with("Failure"))
        .map(|l| l.to_string())
        .collect()
}

#[test]
fn find_unifies_in_both_directions() {
    let output = rumm(&fixtures(), &["find.rmm"]);
    let out = stdout(&output);
    assert!(output.status.success(), "{}{}", out, stderr(&output));
    // 1. finddf: the goal is an instance of the definition `df-tru` (65b1343's case),
    // 2. finddf: the pattern has a metavariable, bound to a part of `df-tru` (the case before 65b1343),
    // 3. the same with `find`,
    // 4. finddf: the pattern has structure where the definition `df-imi` has variables, and a
    //    metavariable where it has structure: both sides are bound at once (tirix/rumm#20).
    assert_eq!(outcomes(&out), vec!["Success", "Success", "Success", "Success"], "{}", out);
    assert!(out.contains("Found match with df-tru"));
    assert!(out.contains("Found match with df-imi"));
    // The first proof really is the definition instantiated with ph := ( ph -> ps ).
    assert!(out.contains("|- ( T. <-> ( ( ph -> ps ) -> ( ph -> ps ) ) )"));
}

#[test]
fn database_error_is_reported_not_a_panic() {
    let output = rumm(&fixtures(), &["missing_include.rmm"]);
    let err = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{}", err);
    assert!(!err.contains("panicked"), "{}", err);
    assert!(err.contains("missing_include.mm"), "the file is named: {}", err);
    assert!(err.contains("No such file"), "the diagnostic is shown: {}", err);
}

#[test]
fn unreadable_script_is_reported_not_a_panic() {
    let output = rumm(&fixtures(), &["no-such-script.rmm"]);
    let err = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{}", err);
    assert!(!err.contains("panicked"), "{}", err);
    assert!(err.contains("no-such-script.rmm"), "{}", err);
}

#[test]
fn cycling_tactics_fail_within_the_depth_budget() {
    let output = rumm(&fixtures(), &["cycle.rmm"]);
    let out = stdout(&output);
    // The process ends normally: no stack overflow (an abort has no exit code), no panic.
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(!stderr(&output).contains("overflow"), "{}", stderr(&output));
    // The cycling proof fails, because the limit was hit (default: 100) ...
    assert!(out.contains("DepthLimitExceeded(100)"), "limit not reported");
    assert!(outcomes(&out)[0].starts_with("Failure"), "{:?}", outcomes(&out));
    // ... and the next proof of the script still runs.
    assert_eq!(outcomes(&out)[1], "Success");
}

#[test]
fn depth_budget_is_set_on_the_command_line() {
    let output = rumm(&fixtures(), &["--max-depth", "10", "cycle.rmm"]);
    let out = stdout(&output);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(out.contains("DepthLimitExceeded(10)"));
    assert!(!out.contains("DepthLimitExceeded(100)"));
    // The trace is no deeper than the budget.
    let deepest = out.lines().map(|l| l.len() - l.trim_start().len()).max().unwrap();
    assert!(deepest <= 12, "indentation {}", deepest);
}

#[test]
fn a_variable_no_goal_fixes_is_proved_as_a_work_variable() {
    // `ax-mp`'s `ph` is a work variable, which `!` binds from the hypotheses (0601ac); it used
    // to be left without substitution, and the export failed.
    let output = rumm(&fixtures(), &["export_panic.rmm"]);
    let out = stdout(&output);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(outcomes(&out), vec!["Success", "Success"], "{}", out);
    assert!(section(&out, 1).contains("qed:1,2:ax-mp |- ps"), "{}", out);
    assert!(out.contains("df-tru"), "the later proof is exported");
}

/// The section of the output for the `n`th proof of a run (1-based): from its
/// `Proof for "<name>":` line to the next one.
fn section(out: &str, n: usize) -> &str {
    let starts: Vec<usize> = out.match_indices("Proof for \"").map(|(i, _)| i).collect();
    let end = starts.get(n).copied().unwrap_or(out.len());
    &out[starts[n - 1]..end]
}

fn succeeded(section: &str) -> bool {
    section.lines().any(|l| l == "Success")
}

#[test]
fn distinct_variables_are_checked_during_the_search() {
    let output = rumm(&fixtures(), &["dv.rmm"]);
    let out = stdout(&output);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let results = outcomes(&out);
    assert_eq!(results.len(), 6, "{}", out);

    // 1. The theorem declares `$d x ph`: the citation of `ax-5` is fine, and the export has the `$d`.
    assert_eq!(results[0], "Success");
    assert!(section(&out, 1).lines().any(|l| l == "$d ph x"), "{}", section(&out, 1));
    assert!(section(&out, 1).contains(":ax-5 "));

    // 2. No `$d` declared: `ax-5` fails as a tactic, `try` reaches the second branch.
    assert_eq!(results[1], "Success");
    let second = section(&out, 2);
    assert!(second.contains("Apply violates $d"), "{}", second);
    assert!(second.contains(":ax-5alt "), "{}", second);
    assert!(!second.contains(":ax-5 "), "{}", second);
    assert!(!second.lines().any(|l| l.starts_with("$d")), "no $d needed: {}", second);

    // 3. Without an alternative the proof fails, naming the constraint.
    assert!(results[2].starts_with("Failure: DistinctVariable"), "{:?}", results);
    assert!(results[2].contains("doesn't declare $d x ph"), "{:?}", results);

    // 4. `ph := x = y` contains `x`, which `$d x ph` forbids even though the theorem declares `$d x y`.
    assert_eq!(results[3], "Success");
    assert!(section(&out, 4).contains(":ax-5alt "));
    assert!(results[4].starts_with("Failure: DistinctVariable"), "{:?}", results);
    assert!(results[4].contains("both contain x"), "{:?}", results);

    // 5. `find` goes past the statement which violates its `$d`.
    assert_eq!(results[5], "Success");
    let found = section(&out, 6);
    assert!(found.contains("Found match with ax-5alt"), "{}", found);
    assert!(!found.contains(":ax-5 "), "{}", found);
}

#[test]
fn statements_from_the_goal_on_cannot_be_cited() {
    let output = rumm(&fixtures(), &["order.rmm"]);
    let out = stdout(&output);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let results = outcomes(&out);
    assert_eq!(results.len(), 5, "{}", out);
    // `later` follows `earlier` and has the same statement (the shape of rehalfcl / rehalfcld).
    assert_eq!(results[0], "Failure: CitedAfterGoal(\"later\")", "{:?}", results);
    assert!(results[1].starts_with("Failure"), "find doesn't see `later` or the goal: {:?}", results);
    assert!(!section(&out, 2).contains("Found match with later"));
    // A theorem can't cite itself either.
    assert!(results[2].starts_with("Failure"), "{:?}", results);
    // The later theorem can cite the earlier one, with `apply` and with `find`.
    assert_eq!(results[3], "Success");
    assert_eq!(results[4], "Success");
    assert!(section(&out, 5).contains("Found match with earlier"));
}

#[test]
fn quiet_leaves_out_the_trace_only() {
    let full = stdout(&rumm(&fixtures(), &["find.rmm"]));
    let output = rumm(&fixtures(), &["--quiet", "find.rmm"]);
    let quiet = stdout(&output);
    assert!(output.status.success(), "{}{}", quiet, stderr(&output));
    assert_eq!(outcomes(&quiet), outcomes(&full), "{}", quiet);
    assert_eq!(quiet.matches("Proof for \"").count(), 4, "each proof keeps its header: {}", quiet);
    assert!(!quiet.contains("Proving "), "no trace: {}", quiet);
    // The outcome and proof of each are printed as in the full output.
    for i in 1..=4 {
        let (_header, rest) = section(&quiet, i).split_once('\n').unwrap();
        assert!(rest.starts_with("Success\n") && full.contains(rest), "proof {} differs: {}", i, quiet);
    }
}

#[test]
fn cite_later_lifts_the_database_order() {
    // Each goal is proved as if it were a new theorem appended at the end of the database: it may
    // cite `later`, and the statement of the goal itself.
    let output = rumm(&fixtures(), &["--cite-later", "order.rmm"]);
    let out = stdout(&output);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(outcomes(&out), vec!["Success"; 5], "{}", out);
}

/// The path of set.mm in `RUMM_SETMM`; `None` (after saying so) when it is not set.
fn setmm() -> Option<String> {
    match std::env::var("RUMM_SETMM") {
        Ok(path) => Some(path),
        Err(_) => {
            println!("skipped: RUMM_SETMM not set");
            None
        }
    }
}

/// Runs `script` on the real set.mm, in a scratch directory. The script `load`s `"examples/rummex1.mm"`
/// or `"set.mm"`, which are replaced by the path of the plain set.mm, or a copy of the example
/// database (which includes set.mm). No file declares a metavariable.
fn run_on_setmm(setmm: &str, script: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let dir = std::env::temp_dir().join(format!("rumm-test-{}-{}", std::process::id(), script.len()));
    fs::create_dir_all(dir.join("examples")).unwrap();
    let example = fs::read_to_string(root.join("rumm/examples/rummex1.mm")).unwrap();
    let example = example
        .lines()
        .map(|l| if l.starts_with("$[") { format!("$[ {} $]", setmm) } else { l.to_string() })
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(dir.join("examples/rummex1.mm"), example).unwrap();
    let script = script.replace("load \"set.mm\"", &format!("load \"{}\"", setmm));
    fs::write(dir.join("script.rmm"), script).unwrap();

    let output = rumm(&dir, &["script.rmm"]);
    let out = stdout(&output);
    let _ = fs::remove_dir_all(&dir);
    assert!(output.status.success(), "{}", stderr(&output));
    out
}

/// The library of `set.rmm`: everything before its first `proof`.
fn set_rmm_library() -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let rmm = fs::read_to_string(root.join("set.rmm")).unwrap();
    let library: Vec<&str> = rmm.lines().take_while(|l| !l.starts_with("proof ")).collect();
    library.join("\n")
}

/// The section of the output for the proof of `name`.
fn section_of<'a>(out: &'a str, name: &str) -> &'a str {
    let header = format!("Proof for \"{}\":", name);
    let section = out.split(&header).nth(1).unwrap_or_else(|| panic!("{} was not run", name));
    section.split("Proof for \"").next().unwrap()
}

/// `set.rmm` with its `load` pointing at the plain set.mm, from its library to its first proof of
/// `rummex1` excluded (which lives in the example database, see `rummex1_on_setmm`).
fn set_rmm_on_plain_setmm() -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let rmm = fs::read_to_string(root.join("set.rmm")).unwrap();
    let rmm = rmm.replace("load \"examples/rummex1.mm\"", "load \"set.mm\"");
    assert!(rmm.contains("load \"set.mm\""), "set.rmm loads the example database");
    let mut lines = vec![];
    let mut skipping = false;
    for line in rmm.lines() {
        if line.starts_with("proof ~rummex1") {
            skipping = true;
        } else if skipping && (line.starts_with("proof ") || line.starts_with("//")) {
            skipping = false;
        }
        if !skipping {
            lines.push(line);
        }
    }
    lines.join("\n")
}

/// Stock proofs of `set.rmm` on the plain set.mm, gated on `RUMM_SETMM`.
#[test]
fn stock_proofs_on_setmm() {
    let Some(setmm) = setmm() else { return };
    let out = run_on_setmm(&setmm, &set_rmm_on_plain_setmm());
    for name in &["ellimc", "ajfval", "ismidb"] {
        assert!(succeeded(section_of(&out, name)), "{} failed", name);
    }
    // The proofs which need `$d` export them.
    assert!(section_of(&out, "ellimc").lines().any(|l| l == "$d y z"));
    assert!(section_of(&out, "ajfval").lines().any(|l| l == "$d x y"));
    // No finished proof holds a metavariable.
    assert!(!out.contains(METAVARIABLE_LABEL_PREFIX), "a metavariable is exported");
    // `inftmrel` used to be reported as a success, though it violates a `$d`.
    let inftmrel = section_of(&out, "inftmrel");
    assert!(!succeeded(inftmrel), "inftmrel must not succeed");
    assert!(inftmrel.contains("DistinctVariable"), "it fails because of a $d");
}

/// `rummex1`, in the plain example database which includes set.mm, gated on `RUMM_SETMM`.
#[test]
fn rummex1_on_setmm() {
    let Some(setmm) = setmm() else { return };
    let script = "load \"examples/rummex1.mm\"\n".to_string() + &set_rmm_library_tactics() + "\nproof ~rummex1\n{ use reals_closure }\n";
    let out = run_on_setmm(&setmm, &script);
    assert!(succeeded(section_of(&out, "rummex1")), "{}", out);
}

/// The tactics of `set.rmm` (everything before its first `proof`, without its `load`).
fn set_rmm_library_tactics() -> String {
    set_rmm_library().lines().filter(|l| !l.starts_with("load ")).collect::<Vec<_>>().join("\n")
}

/// The proofs of the 0526 sample (`reals`, `definition`...), gated on `RUMM_SETMM`. Their
/// `rehalfcl` and `absval` are the shapes which used to go wrong: citing `rehalfcld`, which depends
/// on `rehalfcl`, and `$d`.
#[test]
fn sample_proofs_on_setmm() {
    let sample = fs::read_to_string(fixtures().join("sample_0526.rmm")).unwrap();
    let Some(setmm) = setmm() else { return };
    let library = set_rmm_library().replace("load \"examples/rummex1.mm\"", "load \"set.mm\"");
    let out = run_on_setmm(&setmm, &format!("{}\n{}", library, sample));
    for name in &["rehalfcl", "absval", "reval", "fzval"] {
        let section = section_of(&out, name);
        assert!(succeeded(section), "{} failed: {}", name, section);
    }
    assert!(section_of(&out, "absval").lines().any(|l| l == "$d A x"));
    assert!(section_of(&out, "fzval").lines().any(|l| l == "$d k m"));
    // The proof of `rehalfcl` doesn't cite `rehalfcld`, or anything after it.
    assert!(!section_of(&out, "rehalfcl").contains(":rehalfcld "));
}

/// `solver3.rmm` of mm-tactics (a port of MM1's `tauto`), on `solver3.mm` (set.mm cut after its
/// last goal, `re2luk3`): every one of its 786 propositional tautologies is proved, `trujust` and
/// `df-tru` included (mm-tactics comments them out: rumm panicked writing them out). Its proofs
/// cite `tru`, `pm2.18i`... which come after most of the goals, hence `--cite-later`; `simp-11l`
/// and `simp-11r` nest deeper than the default depth limit.
#[test]
fn solver3_proves_its_786_tautologies() {
    let output = rumm(&fixtures(), &["--quiet", "--cite-later", "--max-depth", "1000", "solver3.rmm"]);
    let out = stdout(&output);
    assert!(output.status.success(), "{}", stderr(&output));
    let proofs = out.matches("Proof for \"").count();
    assert_eq!(proofs, 786, "every proof is run");
    let failed: Vec<String> = out
        .split("Proof for \"")
        .skip(1)
        .filter(|s| !succeeded(s))
        .map(|s| {
            let name = s.split('"').next().unwrap();
            let why = s.lines().find(|l| l.starts_with("Failure")).unwrap_or("no outcome");
            format!("{}: {}", name, why)
        })
        .collect();
    assert!(failed.is_empty(), "{} of {} failed:\n{}", failed.len(), proofs, failed.join("\n"));
}

/// No `.mm` of the tests or the examples declares a metavariable (a `&` symbol, a `$f` of them),
/// yet the stock tactic of the fixtures runs on them.
#[test]
fn databases_declare_no_metavariables() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files: Vec<PathBuf> = fs::read_dir(fixtures()).unwrap().map(|e| e.unwrap().path()).collect();
    files.extend(fs::read_dir(root.join("rumm/examples")).unwrap().map(|e| e.unwrap().path()));
    let mut seen = 0;
    // The fixtures of the refusal tests (0601f) declare such symbols on purpose.
    let refused = |f: &PathBuf| {
        let name = f.file_name().unwrap().to_string_lossy();
        name.starts_with("declares_amp_") || name == "upstream_examples.mm"
    };
    for file in files.iter().filter(|f| f.extension().map_or(false, |e| e == "mm") && !refused(f)) {
        seen += 1;
        let text = fs::read_to_string(file).unwrap();
        assert!(!text.split_whitespace().any(|t| t.starts_with('&')), "{} declares a metavariable", file.display());
    }
    assert!(seen >= 5);
    // A stock tactic, using `&W1`, runs on such a database (and `finddf` on its definition).
    let output = rumm(&fixtures(), &["find.rmm"]);
    assert_eq!(outcomes(&stdout(&output)), vec!["Success", "Success", "Success", "Success"], "{}", stdout(&output));
}

#[test]
fn the_number_of_metavariables_is_not_limited_by_a_declaration() {
    // `&W9` and `&C12` exceed the `&W5`, `&C7`, `&S6` of the former wrapper.
    let output = rumm(&fixtures(), &["many.rmm"]);
    let out = stdout(&output);
    assert!(output.status.success(), "{}{}", out, stderr(&output));
    assert_eq!(outcomes(&out), vec!["Success", "Success"], "{}", out);
    assert!(out.contains("with wff ( &W9 -> &W9 )"), "{}", out);
    assert!(out.contains("with wff &C12 = &C12"), "{}", out);
}

#[test]
fn a_metavariable_has_the_typecode_of_its_letter() {
    let output = rumm(&fixtures(), &["typecode.rmm"]);
    let out = stdout(&output);
    assert!(output.status.success(), "{}{}", out, stderr(&output));
    let results = outcomes(&out);
    // The class metavariable `&C1` for the wff variable `ps`: a tactic error ...
    assert!(results[0].starts_with("Failure: WrongTypecode"), "{:?}", results);
    // ... and for a class variable, fine.
    assert_eq!(results[1], "Success", "{:?}", results);
}

#[test]
fn a_metavariable_never_reaches_a_complete_proof() {
    let output = rumm(&fixtures(), &["unresolved.rmm"]);
    let out = stdout(&output);
    assert!(output.status.success(), "{}{}", out, stderr(&output));
    let results = outcomes(&out);
    assert_eq!(results.len(), 3, "{}", out);
    // A work variable given for a variable is bound by the goal, as in a stepwise request
    // (0601ac): the proofs are complete, with no work variable in the export.
    assert_eq!(results, vec!["Success"; 3], "{:?}", results);
    assert!(section(&out, 1).contains("qed::id |- ( ph -> ph )"));
    assert!(section(&out, 2).contains("qed::id |- ( ph -> ph )"));
    assert!(section(&out, 3).contains("qed::eqid |- c0 = c0"));
    for line in out.lines().filter(|l| l.starts_with("qed:") || l.starts_with("$=")) {
        assert!(!line.contains('&'), "{}", out);
    }
    // A work variable which nothing binds: reported, with its name; no proof exported.
    let output = rumm(&fixtures(), &["loose.rmm"]);
    let out = stdout(&output);
    assert_eq!(outcomes(&out), vec!["Failure: UnresolvedMetavariables(\"&W1\")"], "{}", out);
    assert!(!section(&out, 1).contains("qed:"), "{}", section(&out, 1));
}

/// A database declaring a symbol reserved for work variables is refused at load: one error
/// naming it, no knife redeclaration diagnostic, no proof run (0601f).
#[test]
fn a_database_declaring_a_reserved_symbol_runs_no_proof() {
    let output = rumm(&fixtures(), &["declares_amp.rmm"]);
    let (out, err) = (stdout(&output), stderr(&output));
    assert_eq!(output.status.code(), Some(1), "{}{}", out, err);
    let all = format!("{}{}", out, err);
    assert!(all.contains("\"&W1\""), "{}", all);
    assert!(!all.contains("Redeclared") && !all.contains("Proof for"), "{}", all);
}

/// A batch run binds work variables as a stepwise request does (0601ac): the middle formula of
/// the inner `syl` is fixed by its first subproof, with no `with`.
#[test]
fn a_batch_proof_leaves_a_middle_formula_to_its_subproofs() {
    let output = rumm(&fixtures(), &["chain3.rmm"]);
    let out = stdout(&output);
    assert_eq!(outcomes(&out), vec!["Success"], "{}", out);
    assert!(out.contains("( ps -> th )") && out.contains("( ch -> th )"), "{}", out);
}

/// `--fill-setvars` (0601ad): a setvar work variable nothing binds becomes a setvar the proof
/// doesn't use; a wff one is still a failure.
#[test]
fn fill_setvars_binds_a_leftover_setvar() {
    let out = stdout(&rumm(&fixtures(), &["fill.rmm"]));
    assert_eq!(outcomes(&out), vec!["Failure: UnresolvedMetavariables(\"&S1\")"], "{}", out);
    let out = stdout(&rumm(&fixtures(), &["--fill-setvars", "fill.rmm"]));
    assert_eq!(outcomes(&out), vec!["Success"], "{}", out);
    assert!(out.contains("|- A. x ph"), "{}", out);
    let out = stdout(&rumm(&fixtures(), &["--fill-setvars", "loose.rmm"]));
    assert_eq!(outcomes(&out), vec!["Failure: UnresolvedMetavariables(\"&W1\")"], "{}", out);
}

/// `--fill-setvars` compares variables by name: set.mm's `x` has a local `$f` (`vx.wal`) before
/// its global `vx`, and a setvar work variable kept apart from `x` by a `$d` used to be filled
/// with `x` through it, giving `$d x x`. The `$d` check compares by name too.
#[test]
fn fill_setvars_skips_a_used_setvar_declared_twice() {
    let out = stdout(&rumm(&fixtures(), &["--fill-setvars", "--adopt-dv", "fill_twice.rmm"]));
    assert_eq!(outcomes(&out), vec!["Success"], "{}", out);
    assert!(out.lines().any(|l| l == "$d x y"), "{}", out);
    assert!(!out.contains("$d x x"), "{}", out);
}

/// The arguments of a `use` hold what the work variables bound where it is written hold
/// (tirix/rumm#13), for a formula and for a tactics.
#[test]
fn use_arguments_carry_the_bindings_of_the_caller() {
    let out = stdout(&rumm(&fixtures(), &["use_args.rmm"]));
    assert_eq!(outcomes(&out), vec!["Success", "Success"], "{}", out);
}

/// `--adopt-dv` (0601ad): a `$d` the proof needs and the theorem doesn't declare is exported
/// instead of refused; a pair whose two sides share a variable is refused either way.
#[test]
fn adopt_dv_exports_the_distinct_variables_a_proof_needs() {
    let out = stdout(&rumm(&fixtures(), &["adopt.rmm"]));
    let results = outcomes(&out);
    assert!(results[0].contains("doesn't declare $d x ph"), "{}", out);
    assert!(results[1].contains("both contain x"), "{}", out);
    let out = stdout(&rumm(&fixtures(), &["--adopt-dv", "adopt.rmm"]));
    let results = outcomes(&out);
    assert_eq!(results[0], "Success", "{}", out);
    assert!(section(&out, 1).lines().any(|l| l == "$d ph x"), "{}", out);
    assert!(results[1].contains("both contain x"), "{}", out);
}

/// `id` from `ax-mp`, `ax-1` and `ax-2` on a minimal propositional database (Metamath list,
/// "Work variables for knife-based tools", November 2026). Only the first `ax-1` is given a
/// substitution: the other variables are work variables the later subproofs bind (0601ac).
#[test]
fn id_from_the_first_two_axioms() {
    let output = rumm(&fixtures(), &["--quiet", "id.rmm"]);
    let out = stdout(&output);
    assert_eq!(outcomes(&out), vec!["Success"], "{}", out);
    for line in [
        "1::ax-1        |- ( ph -> ( ph -> ph ) )",
        "2::ax-1         |- ( ph -> ( ( ph -> ph ) -> ph ) )",
        "3::ax-2         |- ( ( ph -> ( ( ph -> ph ) -> ph ) ) -> ( ( ph -> ( ph -> ph ) ) -> ( ph -> ph ) ) )",
        "4:2,3:ax-mp    |- ( ( ph -> ( ph -> ph ) ) -> ( ph -> ph ) )",
        "qed:1,4:ax-mp |- ( ph -> ph )",
    ] {
        assert!(out.lines().any(|l| l == line), "{} missing in {}", line, out);
    }
}
