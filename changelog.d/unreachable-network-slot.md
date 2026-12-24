Fixed

- **A network this host cannot reach no longer holds the last outbound slot.**
  An IPv4-only node could stay one peer short while it dialed IPv6 rows
  (#2787).
- **`setban` during catch-up no longer slows the header search** when the
  banned peer owed an answer (#2792).
