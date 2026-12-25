Fixed

- **`--alert-notify` runs when the warning appears.** It ran only when an RPC that
  lists warnings was called, and that call waited for the command to exit. The
  node now checks each new tip and does not wait for the command (#2828).
