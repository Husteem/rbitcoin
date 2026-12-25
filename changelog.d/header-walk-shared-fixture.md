Changed

- **The late header-winner tests share one fixture and run in parallel.**
  The `header_walk` journeys that exercise a chain winning in a later
  window now build their deterministic chains once and split into separate
  tests. The shared `core_reply` helper takes precomputed hashes, so each
  simulated headers reply no longer rehashes the full chain.
