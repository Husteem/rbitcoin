Fixed

- **Sync on Windows no longer halts at the first sealed `tx.head` segment**,
  about 26.8M transactions in. The node reads files that a completion port
  cannot take by position. `RBITCOIN_IO=pread` is no longer needed for this
  (#2824).
