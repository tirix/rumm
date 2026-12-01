$( For `--fill-setvars` (review of 0601ad): `x` has two `$f`, a local one (as set.mm's
   `vx.wal`) and the global one. The setvar work variable which `$d x y` of `ex` keeps apart
   from `x` must not be filled with `x` through its other `$f`. $)
$c ( ) -> A. = wff setvar |- $.
$( $j syntax 'wff'; syntax 'setvar'; syntax '|-' as 'wff'; $)
$v ph ps x y $.
wph $f wff ph $.
wps $f wff ps $.
${
  vx.wal $f setvar x $.
  wal $a wff A. x ph $.
$}
vx $f setvar x $.
vy $f setvar y $.
wi $a wff ( ph -> ps ) $.
weq $a wff x = y $.
ax-a $a |- ( x = x -> y = y ) $.
${
  $d x y $.
  ex.1 $e |- ( y = y -> x = x ) $.
  ex $a |- x = x $.
$}
th $p |- x = x $= ? $.
