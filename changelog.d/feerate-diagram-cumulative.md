Fixed

- **`getmempoolfeeratediagram` now returns Core's cumulative diagram.**
  It listed each mining chunk's own `{weight, fee}`, with no leading
  `{0, 0}`, sorted by truncated sat/kvB and then by fee, so chunks at
  nearly the same feerate came out by size. It now starts at
  `{weight: 0, fee: 0}` and each later point adds one chunk, in decreasing
  exact feerate, as running sums of sigop-adjusted weight and modified
  fee (#2368).
