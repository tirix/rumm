$( For the test that a `find` candidate which fails leaves none of its bindings to the next
   (0601d). The statements are toys, not sound. $)

$c ( ) -> wff |- $.
$( $j syntax 'wff'; syntax '|-' as 'wff'; $)

$v ph ps ch $.
wph $f wff ph $.
wps $f wff ps $.
wch $f wff ch $.

wi $a wff ( ph -> ps ) $.

$( The first candidate: its conclusion is a variable, so it matches any goal. Its first
   hypothesis fails, its second binds the goal's work variable. $)
${
  c1.1 $e |- ph $.
  c1.2 $e |- ( ph -> ps ) $.
  c1 $a |- ps $.
$}

$( Proves its second hypothesis's shape for `find`'s first tactics, and is the second
   candidate. $)
k2 $a |- ( ph -> ( ( ps -> ps ) -> ch ) ) $.

id $a |- ( ph -> ph ) $.
