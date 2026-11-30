#!/usr/bin/env python3
"""Build a Metamath proof step by step with Rumm, on set.mm, and verify it with metamath-exe.

    prover.py doctor                  check the setup (SETMM, RUMM, METAMATH)
    prover.py start                   start rumm serve on set.mm + the theorem file (~3 s, once)
    prover.py init <label>            new proof state: the theorem's hypotheses h1.. and goal qed
    prover.py apply <goal> '<tactic>' apply a tactic to an open goal; prints the new state
    prover.py show                    print the state (worksheet, OPEN goals, UNBOUND metavariables)
    prover.py undo                    go back one apply
    prover.py tactic                  once PROVED: one Rumm tactic for the whole proof
    prover.py lemma <label>           a set.mm statement with its hypotheses, in order
    prover.py search '<fragment>'     set.mm assertions whose |- statement contains the fragment
    prover.py check <file.rmm>        run rumm on the file, then verify its proofs with metamath-exe
    prover.py stop                    stop the server

Environment:
    SETMM     path to set.mm (required)
    RUMM      rumm binary (default: target/debug/rumm of this repository)
    METAMATH  metamath-exe binary (default: `metamath` on PATH)
    THEOREMS  the theorem file (default: poc1.mm next to this script)

Work files go to .work/ next to this script.
"""
import json, os, re, shutil, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
WORK = os.path.join(HERE, ".work")
FIFO, OUT, PID = (os.path.join(WORK, n) for n in ("rq", "rs", "pid"))
STATE, HIST = os.path.join(WORK, "state.json"), os.path.join(WORK, "history.json")
DB = os.path.join(WORK, "db.mm")


def die(msg, code=1):
    print("error:", msg, file=sys.stderr)
    sys.exit(code)


# ---------- setup ----------

def setmm():
    p = os.environ.get("SETMM")
    if not p:
        die("SETMM is not set: export SETMM=/path/to/set.mm")
    p = os.path.abspath(os.path.expanduser(p))
    if not os.path.isfile(p):
        die(f"SETMM={p}: no such file")
    return p


def binary(var, default, hint):
    p = os.path.expanduser(os.environ.get(var) or default)
    found = shutil.which(p)
    if not found:
        die(f"{var}={p}: not found. {hint}")
    return os.path.abspath(found)


def rumm():
    return binary("RUMM", os.path.join(HERE, "..", "..", "..", "target", "debug", "rumm"),
                  "Build it (`cargo build` in the rumm repository) or set RUMM.")


def metamath():
    return binary("METAMATH", "metamath", "Install metamath-exe or set METAMATH.")


def theorems():
    p = os.path.abspath(os.environ.get("THEOREMS") or os.path.join(HERE, "poc1.mm"))
    if not os.path.isfile(p):
        die(f"theorem file {p} not found")
    return p


def build_db(text=None):
    """.work/db.mm: set.mm (linked, so the include is a plain name) followed by the theorems."""
    os.makedirs(WORK, exist_ok=True)
    link = os.path.join(WORK, "set.mm")
    if os.path.lexists(link):
        os.remove(link)
    os.symlink(setmm(), link)
    body = open(theorems()).read() if text is None else text
    open(DB, "w").write("$[ set.mm $]\n\n" + body)


def doctor():
    print("SETMM    ", setmm(), f"({os.path.getsize(setmm()) // 2**20} MB)")
    print("RUMM     ", rumm())
    print("METAMATH ", metamath())
    print("THEOREMS ", theorems())
    print("server   ", "running" if running() else "stopped (starts by itself on the first apply)")
    print("ok")


# ---------- server ----------

def running():
    try:
        os.kill(int(open(PID).read()), 0)
        return True
    except (OSError, ValueError):
        return False


def start(quiet=False):
    if running():
        if not quiet:
            print("server already running")
        return
    exe = rumm()
    build_db()
    for p in (FIFO, OUT):
        if os.path.exists(p):
            os.remove(p)
    os.mkfifo(FIFO)
    open(OUT, "w").close()
    # `tail -f` keeps the fifo open between requests; own process group, so `stop` ends both.
    proc = subprocess.Popen(f'tail -f rq | "{exe}" serve --db db.mm >> rs 2>/dev/null',
                            shell=True, start_new_session=True, cwd=WORK)
    open(PID, "w").write(str(proc.pid))
    r = send({"method": "ping"})
    if not r.get("ok"):
        die(f"server failed to start: {r}")
    if not quiet:
        print("server ready")


def stop():
    if running():
        os.killpg(int(open(PID).read()), 15)
    for p in (FIFO, PID):
        if os.path.exists(p):
            os.remove(p)
    print("server stopped")


def send(req, timeout=600):
    if not running():
        start(quiet=True)
    req["id"] = rid = str(time.time_ns())
    with open(FIFO, "w") as f:
        f.write(json.dumps(req) + "\n")
    t0 = time.time()
    while time.time() - t0 < timeout:
        if not running():
            die("the server stopped (database failed to load?); run: prover.py start")
        with open(OUT) as f:
            for line in f:
                if rid in line:
                    r = json.loads(line)
                    if r.get("id") == rid:
                        return r
        time.sleep(0.05)
    die("no response from the server")


# ---------- reading statements ----------

def strip_comments(text):
    return re.sub(r"(?s)\$\(.*?\$\)", " ", text)


def scan(tokens, label):
    """(hypotheses [(label, expr)], kind, expr) for `label`, from a token list."""
    scopes, i = [[]], 0
    while i < len(tokens):
        t = tokens[i]
        if t == "${":
            scopes.append([])
        elif t == "$}":
            scopes.pop()
        elif t in ("$e", "$p", "$a") and i > 0:
            lab, j = tokens[i - 1], i + 1
            while tokens[j] not in ("$.", "$="):
                j += 1
            expr = " ".join(tokens[i + 1:j])
            if t == "$e":
                scopes[-1].append((lab, expr))
            elif lab == label:
                return [h for s in scopes for h in s], t, expr
            i = j
        i += 1
    return None


def lemma(label):
    text = open(setmm()).read()
    m = re.search(r"(?m)^\s*" + re.escape(label) + r"\s+\$[pa]\s", text)
    if not m:
        die(f"{label}: no $p or $a with that label in set.mm")
    # From the innermost scope still open at the statement (the $e in force are declared there).
    head = strip_comments(text[:m.start()])
    depth, cut = 0, 0
    for tok in reversed(list(re.finditer(r"(?<!\S)\$[{}](?!\S)", head))):
        if tok.group() == "$}":
            depth += 1
        elif depth == 0:
            cut = tok.start()
            break
        else:
            depth -= 1
    end = text.find("$.", m.end())
    region = head[cut:] + text[m.start():end + 2]
    found = scan(region.split(), label)
    if not found:
        die(f"could not read {label}")
    hyps, kind, expr = found
    for n, (h, e) in enumerate(hyps, 1):
        print(f"  hyp {n}  {h} $e {e}")
    print(f"  {label} ${kind[1]} {expr}")


def search(fragment):
    frag = " ".join(fragment.split())
    n = 0
    with open(setmm()) as f:
        for line in f:
            m = re.match(r"\s*(\S+) \$([pa]) \|- (.*?)\s*(\$=|\$\.)", line)
            if m and frag in m.group(3):
                print(f"{m.group(1)} ${m.group(2)} |- {m.group(3)}")
                n += 1
                if n == 40:
                    print("... (first 40; refine the fragment)")
                    break
    if not n:
        print("no match (statements spanning several lines are not searched)")


# ---------- proof state ----------

def load():
    if not os.path.exists(STATE):
        die("no proof state: prover.py init <label>")
    return json.load(open(STATE))


def save(state, reset=False):
    hist = [] if reset or not os.path.exists(HIST) else json.load(open(HIST))
    if not reset and os.path.exists(STATE):
        hist.append(json.load(open(STATE)))
    json.dump(hist, open(HIST, "w"))
    json.dump(state, open(STATE, "w"), indent=1)


def init(label):
    found = scan(strip_comments(open(theorems()).read()).split(), label)
    if not found or found[1] != "$p":
        die(f"{label}: no $p with that label in {theorems()}")
    hyps, _, expr = found
    steps = [{"label": f"h{n}", "expr": e, "ref": h, "hyps": []} for n, (h, e) in enumerate(hyps, 1)]
    steps.append({"label": "qed", "expr": expr, "ref": None, "hyps": []})
    os.makedirs(WORK, exist_ok=True)
    save({"theorem": label, "steps": steps, "dv": []}, reset=True)
    show()


def show(state=None):
    state = state or load()
    for s in state["steps"]:
        print(f"{s['label']}:{','.join(s['hyps'])}:{s['ref'] or '?'} {s['expr']}")
    if state["dv"]:
        print("$d:", " ".join(f"{a},{b}" for a, b in state["dv"]))
    goals = [s["label"] for s in state["steps"] if s["ref"] is None]
    mvars = sorted(set(re.findall(r"&[A-Z]\d+", " ".join(s["expr"] for s in state["steps"]))))
    print("OPEN:", ", ".join(goals) or "none", "| UNBOUND:", " ".join(mvars) or "none")
    if not goals and not mvars:
        print("PROVED")


def apply(goal, tactic):
    r = send({"method": "apply", "state": load(), "goal": goal, "tactic": tactic})
    if not r["ok"]:
        print(f"FAILED ({r['error']['kind']}): {r['error']['message']}")
        for w in r.get("warnings", []):
            print("warning:", w)
        sys.exit(2)
    save(r["state"])
    print("produced:", r["produced"], "updated:", r["updated"], "removed:", r["removed"])
    show(r["state"])


def undo():
    hist = json.load(open(HIST)) if os.path.exists(HIST) else []
    if not hist:
        die("nothing to undo")
    json.dump(hist.pop(), open(STATE, "w"), indent=1)
    json.dump(hist, open(HIST, "w"))
    show()


def tactic():
    state = load()
    by = {s["label"]: s for s in state["steps"]}
    if any(s["ref"] is None for s in state["steps"]):
        die("the state still has open goals")

    def t(lab):
        s = by[f"h{lab}" if lab.isdigit() else lab]
        if s["label"].startswith("h"):
            return "!"
        return "{ apply ~" + s["ref"] + "".join(" " + t(h) for h in s["hyps"]) + " }"

    print(f"proof ~{state['theorem']} {t('qed')}")


# ---------- final check ----------

def check(rmm):
    exe, mmexe = rumm(), metamath()
    body = open(theorems()).read()
    build_db(body)
    script = open(rmm).read()
    script = re.sub(r'(?m)^\s*load\s+"[^"]*"', 'load "db.mm"', script)
    if 'load "db.mm"' not in script:
        script = 'load "db.mm"\n' + script
    open(os.path.join(WORK, "check.rmm"), "w").write(script)

    print("== rumm", os.path.basename(rmm))
    out = subprocess.run([exe, "--quiet", "check.rmm"], cwd=WORK, capture_output=True, text=True)
    if out.returncode != 0:
        print(out.stdout + out.stderr)
        die("rumm could not run the file")
    proofs, failed = {}, []
    for block in re.split(r'(?m)^Proof for "', out.stdout)[1:]:
        label = block.split('"', 1)[0]
        m = re.search(r"(?ms)^\$=(.*?\$\.)", block)
        if "\nSuccess" in block and m:
            proofs[label] = " ".join(("$=" + m.group(1)).split())
            print(f"{label}: proof found  {proofs[label]}")
        else:
            fail = re.search(r"(?m)^Failure.*$", block)
            failed.append(label)
            print(f"{label}: {fail.group(0) if fail else 'no proof'}")
    if not proofs and not failed:
        die("no `proof` line in the file")

    for label, proof in proofs.items():
        pat = re.compile(r"(?s)(\b" + re.escape(label) + r"\s+\$p\s.*?)\$=\s+\?\s+\$\.")
        body, n = pat.subn(lambda m: m.group(1) + proof, body, count=1)
        if not n:
            die(f"{label} $p ... $= ? $. not found in {theorems()}")
    build_db(body)

    print("== metamath-exe")
    verified = []
    for label in proofs:
        out = subprocess.run([mmexe, "read db.mm", f"verify proof {label}", "exit"],
                             cwd=WORK, capture_output=True, text=True)
        text = out.stdout + out.stderr
        if "?Error" in text or out.returncode != 0:
            print(text[text.find("verify proof"):] if "verify proof" in text else text)
            print(f"{label}: REJECTED")
        else:
            verified.append(label)
            open(os.path.join(WORK, f"{label}.proof"), "w").write(proofs[label] + "\n")
            print(f"{label}: VERIFIED")
    ok = not failed and len(verified) == len(proofs)
    print(f"== {'OK' if ok else 'NOT OK'}: {len(verified)} verified, "
          f"{len(proofs) - len(verified)} rejected, {len(failed)} without proof")
    sys.exit(0 if ok else 1)


def main(a):
    cmds = {"doctor": (doctor, 0), "start": (start, 0), "stop": (stop, 0), "init": (init, 1),
            "apply": (apply, 2), "show": (show, 0), "undo": (undo, 0), "tactic": (tactic, 0),
            "lemma": (lemma, 1), "search": (search, 1), "check": (check, 1)}
    if not a or a[0] not in cmds or len(a) - 1 != cmds[a[0]][1]:
        print(__doc__)
        sys.exit(1)
    cmds[a[0]][0](*a[1:])


if __name__ == "__main__":
    main(sys.argv[1:])
