Changed

- **Replace `set_sh_rebuild_hook_for_test` with an RAII phased `ShRebuild`**
  (`begin_sh_rebuild`, `drain_and_wipe`, `collect`, `publish`,
  `publish_observed`), production wait counters (`sh_drain_waiting`,
  `sh_build_waiters`), and a compile-time `&ShFreeze` witness on
  `apply_sh_unlink_batch`, migrating all tests in `rbitcoin-query` and
  `rbitcoin-node`.
- **Delete `inject_sh_rebuild_failures_for_test` and
  `sh_rebuild_failures_left_for_test`** in favor of handle-keyed
  `arm_fail_flush` on `ovf_file` plus a production `sh_rebuild_failures`
  counter.
- **Delete `set_sh_include_hwm_fail_for_test`** (replaced by obstructing
  `scripthash.include_hwm.tmp` with a directory in `tests/root.rs`).
- **Decompose `catchup.rs` tail backfill and finalize observers**
  (`sample_sh_backfill_tail`, `apply_sh_backfill_sample`,
  `finalize_sh_runs_observed`, `finalize_sh_unsorted_observed`) and delete
  `set_sh_backfill_after_sample_for_test` and
  `set_sh_backfill_on_ready_for_test`.
- **Delete `set_seqsigwit_pin_rollback_hook_for_test`** (replaced by
  `arm_fail_dir_sync_after(1, 1)` + removing `seqsigwit.pins` before
  `flush_for_shutdown`) and **`set_take_disconnect_hook_for_test`** (holding
  `disconnect_log` across `*seen_gen = gen`).
- **Shrink `lint/for-test-baseline.txt` from 13 files / 22 hooks to 10 files /
  14 hooks** (`catchup.rs`, `connect.rs`, and `sh_degraded.rs` removed;
  `lib.rs: 3 -> 1`).
