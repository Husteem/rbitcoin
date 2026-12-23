Changed

- **Replace the four Class C `FAIL_*` global `BTreeSet`s in `rbitcoin-store`
  with handle-keyed `io_handle` faults (`arm_fail_pwrite`, `arm_fail_flush`,
  `arm_fail_sync`)** and route `page_guard` data syncs through
  `file::sync_file_data`.
- **Delete `ConfirmedTable::set_raw_for_test` and
  `Query::leave_height_index_gap_for_test`** (dropping both from
  `lint/for-test-baseline.txt`).
- **Gate five release-build thread-local test probes/overrides**
  (`DELTA_RECORD_*`, `TEST_CLASS_C_INRAM_MAX`, `HEADER_LOOKUP_N`,
  `UNRECORDED_WALK_CAP`, and `PARENT_CHECK_CLOCK`) behind
  `#[cfg(debug_assertions)]`.
- **Tighten ten internal `accept_branch_*` helpers** in
  `rbitcoin-net/src/chain.rs` to private methods.
