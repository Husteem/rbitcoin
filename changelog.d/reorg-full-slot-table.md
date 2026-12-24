Fixed

- **A reorg with a full mempool slot table keeps a returned parent for its
  child.** Each returned transaction used to take the slot of the cheapest one
  in the pool, which could be the parent that came back just before it. The
  pool now drops what pays least once, after all of them are back. It holds up
  to 983,040 transactions; the rest of the table is left for a reorg or a
  package (#2626).
- **At that limit, a cheap transaction no longer takes the slot of one that
  pays more.** A package that fails a check of one of its members no longer
  costs another transaction its place either. One that is too cheap for the
  full pool still can, as before, and so can one that finds no slot free at
  all (#2626).
