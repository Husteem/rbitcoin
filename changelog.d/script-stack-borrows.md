Changed

- **The script interpreter no longer copies stack items.** A witness item or
  a script push on the stack is now a reference into the transaction, so
  `OP_DUP`, `OP_PICK`, and `OP_2ROT` cost the same for a 520-byte item as for
  a 1-byte one. Script results are unchanged.
