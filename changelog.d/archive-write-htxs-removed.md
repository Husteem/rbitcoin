Removed

- **`arch_write_htxs_ms` is gone from `ibd: perf_full`.** The confirm path
  stores header ranges in the Class C commit, not the archive write, so the
  field always read 0 on a running node. Only the test-only
  `archive_commit_plan` path fed it, and it added the put after the write
  total was noted, so `archive_phase_stats_cover_plan_and_commit_wall`
  failed on slow macOS runners. That test now allows no slack.
