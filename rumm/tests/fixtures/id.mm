$( A minimal propositional database: implication, modus ponens and the first two axioms,
   for the proof of `id` from them (Metamath list, "Work variables for knife-based tools",
   November 2026). $)
$c ( ) -> wff |- $.
$( $j syntax 'wff'; syntax '|-' as 'wff'; $)
$v ph ps ch $.
wph $f wff ph $.
wps $f wff ps $.
wch $f wff ch $.
wi $a wff ( ph -> ps ) $.
${
  min $e |- ph $.
  maj $e |- ( ph -> ps ) $.
  ax-mp $a |- ps $.
$}
ax-1 $a |- ( ph -> ( ps -> ph ) ) $.
ax-2 $a |- ( ( ph -> ( ps -> ch ) ) -> ( ( ph -> ps ) -> ( ph -> ch ) ) ) $.
id $p |- ( ph -> ph ) $= ? $.
