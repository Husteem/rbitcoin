Changed

- **`--connect` connects only to the peers it names, during catch-up too.**
  Catch-up filled its free slots from the peers file, and a name that did not
  resolve at start-up sent every dial there. A name that does not resolve is
  now logged and looked up again (#2827).

Fixed

- **A network this host cannot reach no longer holds the last outbound slot.**
  An IPv4-only node could stay one peer short while it dialed IPv6 rows
  (#2787).
- **`setban` during catch-up no longer slows the header search** when the
  banned peer owed an answer (#2792).
