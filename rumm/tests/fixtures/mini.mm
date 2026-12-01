$( A tiny propositional database for the Rumm tests. $)

$c ( ) -> <-> wff |- T. $.
$( $j syntax 'wff'; syntax '|-' as 'wff'; $)

$v ph ps ch $.
wph $f wff ph $.
wps $f wff ps $.
wch $f wff ch $.

wi $a wff ( ph -> ps ) $.
wb $a wff ( ph <-> ps ) $.
wtru $a wff T. $.

${
  min $e |- ph $.
  maj $e |- ( ph -> ps ) $.
  ax-mp $a |- ps $.
$}
ax-1 $a |- ( ph -> ( ps -> ph ) ) $.

$( Definition of the truth constant. $)
df-tru $a |- ( T. <-> ( ph -> ph ) ) $.

$( A definition with variables on both sides, for the two-sided unification of finddf. $)
df-imi $a |- ( ( ph -> ps ) <-> ( ph -> ( ph -> ps ) ) ) $.

$( Targets of the tests. $)
dfinst $p |- ( T. <-> ( ( ph -> ps ) -> ( ph -> ps ) ) ) $= ? $.
dftru $p |- ( T. <-> ( ph -> ph ) ) $= ? $.
dfmix $p |- ( ( ( ch -> ch ) -> T. ) <-> ( ( ch -> ch ) -> ( ( ch -> ch ) -> T. ) ) ) $= ? $.
${
  cyc.1 $e |- ph $.
  cyc $p |- ps $= ? $.
$}
${
  panics.1 $e |- ph $.
  panics.2 $e |- ( ph -> ps ) $.
  panics $p |- ps $= ? $.
$}
