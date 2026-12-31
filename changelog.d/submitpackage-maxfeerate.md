Fixed

- **`submitpackage` now checks `maxfeerate` per member during mempool admit.**
  Each member's `maxfeerate` check runs inside `plan_after_script` after
  individual relay-floor pre-checks, single-member TRUC, cluster,
  ephemeral-spend, and replacement checks (and before scripts), with a
  pre-check pass over package-eval remainders before aggregate relay-floor
  checks. Post-commit orphan promotion excludes full-request wtxids, and
  response assembly only refreshes admitted or exact-witness duplicate slots
  so children of refused parents, concurrent relays, and waiting orphans do
  not misreport or bypass `maxfeerate` (#2016).
