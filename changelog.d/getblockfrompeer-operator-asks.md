Fixed

- **`getblockfrompeer` operator asks survive compact retries, catch-up and peer takeovers.**
  A compact fill that retries after a mutated body or a failed `blocktxn`
  keeps the operator's or fallback's mark. A body refused because catch-up
  owns the chain waits on the session for the first heartbeat after catch-up
  instead of being dropped. A moved ask is not requeued on the old session,
  and a newer request on another session cancels an older queued ask. A
  compact `notfound` no longer settles an outstanding full-block ask, and a
  `notfound` spends a moved-ask mark.
