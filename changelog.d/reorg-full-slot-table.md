Fixed

- **A reorg with a full mempool slot table keeps a returned parent for its
  child.** Each returned transaction used to take the slot of the cheapest one
  in the pool, which could be the parent that came back just before it. The
  pool now drops what pays least once, after all of them are back. It holds up
  to 983,040 transactions; the rest of the table is left for a reorg or a
  package (#2626).
- **A cheap transaction no longer takes the slot of one that pays more** when
  the slot table is full, and a package that fails no longer costs another
  transaction its place (#2626).
