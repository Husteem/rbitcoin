Fixed

- **Electrum `blockchain.transaction.broadcast_package` answers Core's
  `submitpackage` object with `verbose=true` and the 1.6 dictionary derived
  from it without `verbose`.** Previously, non-verbose success answered the
  string `"success"` and refusals answered a JSON-RPC error, while `verbose=true`
  keyed `tx-results` by txid with `allowed` and returned a daemon error on
  refusal. It now runs the RPC `submitpackage` path (keeping a valid member in
  the pool when a later member fails, matching Core and Esplora
  `POST /txs/package`), returning `package_msg`, `tx-results` keyed by wtxid,
  and `replaced-transactions` when `verbose=true`, and deriving
  `{"success": true}` or `{"success": false, "errors": [{"txid", "error"}]}`
  when `verbose=false`. Malformed params, over-size or unsorted packages, and
  a missing mempool remain JSON-RPC errors.
