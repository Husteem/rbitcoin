Changed

- **Unify the IBD rewind post-prepare commit tail** in
  `rbitcoin-ibd/src/ibd/reorg.rs`, drop two redundant `try_apply_exploration`
  calls after `rewind_off_coord_lock`, and delete
  `settle_disconnected_heavier_for_test` (migrating its test callers to
  `reorg::consider_disconnected_heavier`).
- **Type `ConfirmRejectClass::SoftWire(SoftWireKind)`** (`BadPrev`, `Mutated`,
  `Context`) and drop the four live string parses in
  `rbitcoin-ibd/src/ibd/events/mod.rs`. Preserve pre-isolation `SoftWireKind`
  on `ConfirmEvent::Reject` so batched off-path `BadPrev` still evicts its fork
  suffix after isolation to `Cascade`.
- **Switch stale-plan errors in `rbitcoin-query`** (`archive.rs`, `connect.rs`,
  `confirm_run/lookup.rs`, `confirm_run/write.rs`) to `StoreError::Stale` and
  map `StoreError::Stale` (and `NetError::Store` carrying those stale messages)
  to `Cascade`, while `StoreError::Corrupt` and `ConsensusError::Internal` map
  to `EngineFault`.
- **Remove never-`None` `Option<&ChainHub>` and redundant `Option<&Query>`
  parameters** across IBD reject handlers and `drop_dead_path`.
