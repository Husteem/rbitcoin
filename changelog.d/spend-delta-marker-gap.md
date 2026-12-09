Fixed

- **A `spent.delta` commit older than `spend_durable` no longer leaves those spends unspent.** Open replays from the commit's sealed tip when the marker is ahead of it, and a checkpoint with no new spends records that tip on the commit. A disconnect lowers that tip with the chain. The freeze tip stays below a spend annotate that failed as the freeze started. Stop the node before copying a datadir.
