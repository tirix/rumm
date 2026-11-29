$( For the batch test of a work variable left unbound (0601ac): `k` (a toy, not sound) proves
   anything of its shape, so nothing fixes the `ph` of `id` below it. $)
$c ( ) -> wff |- $.
$( $j syntax 'wff'; syntax '|-' as 'wff'; $)
$v ph ps $.
wph $f wff ph $.
wps $f wff ps $.
wi $a wff ( ph -> ps ) $.
${
  min $e |- ph $.
  maj $e |- ( ph -> ps ) $.
  ax-mp $a |- ps $.
$}
id $a |- ( ph -> ph ) $.
k $a |- ( ph -> ps ) $.
goal $p |- ps $= ? $.
