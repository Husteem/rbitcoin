Fixed

- **1p1c pairs, packages, and `submitpackage` commit atomically under one
  write lock.** All member scripts are staged off-lock against `TestedMembers`
  (with `allow_replacement` decoupled from `tested`), then the whole batch
  commits, trims once (`evict_to_budget`), rolls back synchronously in-lock
  (`rollback_batch` + `UnlinkedVictim`) if any member fails or trim drops one,
  syncs deaths once, and publishes side tables and announcements before
  releasing `MempoolHub::inner`. Removes tentative mempool marks,
  `Tentative`/`TentativeGuard`, `wait_any_tentative`, `settled_in_pool`,
  `tentative_waiters`, `pause_after_tentative_commit`,
  `pause_after_broadcast_admit`, and async package/pair rollback paths.
  `reorg_reaccept` keeps its `begin_reorg`/`end_reorg` slot-table protection.
