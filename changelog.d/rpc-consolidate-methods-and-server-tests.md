Changed

- **RPC method and HTTP server test clusters in `rbitcoin-rpc` are consolidated onto shared contexts, `gbt_app` fixtures, and table-driven neighborhoods.** Repetitive micro-tests covering `getblock` tip/reorg/undo errors, empty-context `testmempoolaccept`/REST checks, `getmininginfo` reorg sampling, package edge cases, submit-reject mapping, TCP auth/REST-off gates, busy `gettxoutsetinfo` rejection, empty work-queue 503s, REST reply-byte budgets, and per-surface store-budget ceilings now share setup without dropping assertions or mutant coverage.
