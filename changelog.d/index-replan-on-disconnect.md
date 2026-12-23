Fixed

- **A reorg during a block index build no longer stops the node.** When a block was disconnected while `rbtc-idx-wb` was planning or reading the heights it was about to index (`--block-filter-index`, `--sp-tweaks`), the missing height was reported as store corruption and the node shut down. The builder now starts again from the index watermarks. The same error on an unchanged chain still stops the node.
