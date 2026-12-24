Fixed

- **Turning `--sh-index` back on after a crash no longer leaves payments out of
  address history.** An index from an older version could name creates that a
  crash cut. A run with the index off then reused those numbers, and nothing
  noticed when it was on again. The start with the index off now drops such an
  index, and it is rebuilt when turned on (#2039).
