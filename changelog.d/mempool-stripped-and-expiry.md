Security

- **A copy of a segwit transaction with its witness removed no longer blocks
  the real one.** The mempool told such a copy from an invalid transaction by
  the text of the script error, and missed P2WPKH and P2SH-P2WPKH. Any peer
  could send the copy and have the real transaction's txid recorded as
  invalid, and its children were then dropped until restart. The copy is now
  recognized from the outputs it spends, as Bitcoin Core does, and its id
  enters no reject cache.
- **Mempool expiry removes a child that is admitted while it runs.** Expiry
  listed the descendants and removed them under two separate locks. A child
  admitted in between stayed in the pool with its parent gone.
