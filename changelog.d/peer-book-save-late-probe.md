Fixed

- **A full peer book keeps what the node learned when it shuts down.** The final
  save merged the live book into an older copy, which put evicted addresses back
  and dropped the new ones (#2829).
- **A late reply to a header probe clears the timeout counted for it.** During
  initial sync a slow but honest peer could be disconnected after two late
  replies (#2829).
