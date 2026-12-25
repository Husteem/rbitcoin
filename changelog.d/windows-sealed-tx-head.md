Fixed

- **Sync on Windows no longer halts at the first sealed `tx.head` segment**,
  about 26.8M transactions in. The node reads files that a completion port
  cannot take by position. `RBITCOIN_IO=pread` is no longer needed for this
  (#2824).
- **Windows: a table file can be read from more than one thread.** A file
  works with the completion port of one thread only. A read from another
  thread failed, which stopped the block-index writer or a silent-payment scan.
- **Windows: a read no longer hangs when a new file gets the handle value of a
  closed one** and another thread read it first. The node aborted after 120
  seconds.
