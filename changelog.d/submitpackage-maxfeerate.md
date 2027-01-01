Fixed

- **`submitpackage` checks `maxfeerate` at the same point as Core.** A
  member's own checks, such as relay fee, TRUC, cluster, and replacement
  rules, come first, so a member that fails one reports that error instead of
  `max feerate exceeded`. Checks on the package as a whole come after. A
  member over the limit also cannot enter later as a waiting orphan when its
  parent is accepted (#2016).
