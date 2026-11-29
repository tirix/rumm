"""Cuts set.mm after the theorem LABEL, for a small test database.

    python3 cut_setmm.py <set.mm> <LABEL> <out.mm>

Keeps every statement of set.mm up to the end of LABEL's $p, then of the rest only the
declarations and syntax ($c $v $f, the $a which are not of |-, the ${ $} scopes), which
metamath-knife's grammar needs: set.mm declares some variables globally only later, and its
`$j type_conversions` hint (setvar as class) comes much later. Comments are dropped, except the
$j ones (grammar hints). A scope left empty (all its statements dropped) is dropped too.

    python3 cut_setmm.py --prune <file.mm>

Drops the empty scopes of a cut database in place."""
import re, sys

def prune(lines):
    """`lines` without the scopes holding nothing (`${` then `$}`, nested ones included)."""
    kept = []
    for line in lines:
        if line.strip() == '$}' and kept and kept[-1].strip() == '${':
            kept.pop()
        else:
            kept.append(line)
    return kept

if sys.argv[1] == '--prune':
    path = sys.argv[2]
    lines = open(path, encoding='utf8').read().splitlines(keepends=True)
    pruned = prune(lines)
    open(path, 'w', encoding='utf8').write(''.join(pruned))
    print('dropped', (len(lines) - len(pruned)) // 2, 'empty scopes')
    sys.exit()

src, label, dst = sys.argv[1:]
txt = open(src, encoding='utf8').read()
tok = re.compile(r'\S+')
end = re.compile(r'(?<!\S)\$\.(?!\S)')
out = []
i = 0; lab = None; after = False; kept = dropped = 0
while True:
    m = tok.search(txt, i)
    if not m:
        break
    t = m.group(); i = m.end()
    if t == '$(':
        k = txt.find('$)', i)
        if txt[i:k].split()[:1] == ['$j']:
            out.append('$(' + txt[i:k] + '$)\n')
        i = k + 2
        continue
    if t in ('${', '$}'):
        out.append(t + '\n')
        continue
    if t in ('$c', '$v', '$f', '$e', '$a', '$p', '$d'):
        k = end.search(txt, i)
        body = txt[i:k.start()].split()
        i = k.end()
        keep = not after or t in ('$c', '$v', '$f') or (t == '$a' and body[0] != '|-')
        if keep:
            out.append((lab + ' ' if lab else '') + t + ' ' + ' '.join(body) + ' $.\n')
            kept += 1
        else:
            dropped += 1
        if t == '$p' and lab == label:
            after = True
        lab = None
        continue
    lab = t
assert after, label + ' not found'
open(dst, 'w', encoding='utf8').write(''.join(prune(out)))
print('kept', kept, 'statements, dropped', dropped)
