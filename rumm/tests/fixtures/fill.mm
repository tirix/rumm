$( For `--fill-setvars` (0601ad): the proof of `th` goes through `A. x ph` for some `x` which
   nothing fixes. $)
$c ( ) -> A. wff setvar |- $.
$( $j syntax 'wff'; syntax 'setvar'; syntax '|-' as 'wff'; $)
$v ph ps x y $.
wph $f wff ph $.
wps $f wff ps $.
vx $f setvar x $.
vy $f setvar y $.
wi $a wff ( ph -> ps ) $.
wal $a wff A. x ph $.
${
  min $e |- ph $.
  maj $e |- ( ph -> ps ) $.
  ax-mp $a |- ps $.
$}
${
  ax-gen.1 $e |- ph $.
  ax-gen $a |- A. x ph $.
$}
sp $a |- ( A. x ph -> ph ) $.
${
  th.1 $e |- ph $.
  th $p |- ph $= ? $.
$}
