Added

- **`--prune-seqsigwit-keep-heights N` sets how long pruned witness stays.** The floor and the default are 288. There is no maximum. A value above 20160 warns and is still accepted. Growing it does not restore witness already dropped. The decoded RAM cache stays at most 288 heights. `getblockchaininfo` reports `seqsigwit_keep_heights`.
