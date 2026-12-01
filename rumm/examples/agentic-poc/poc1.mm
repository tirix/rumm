$( The theorem the agent proves. It is not in set.mm.

   This file is not a database on its own: prover.py appends it to set.mm
   (found through $SETMM) in .work/db.mm. Keep the proof as `$= ? $.`: the
   verified proof is written to .work/poc1.proof, not here. $)

${
  poc1.1 $e |- ( ph -> ps ) $.
  poc1.2 $e |- ( ps -> ch ) $.
  poc1.3 $e |- ( ch -> th ) $.
  $( Chain the three implications, and conjoin the end of the chain with its
     first link. $)
  poc1 $p |- ( ph -> ( th /\ ps ) ) $= ? $.
$}
