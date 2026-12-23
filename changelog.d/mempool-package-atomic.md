Fixed

- **A package admit is all-or-nothing.** `accept_package` (Electrum
  `broadcast_package`) refused conflicting or mutually evicting package members
  only after admitting them, so a failed package could return an error while
  one member stayed in the mempool and was announced. A package now rejects
  two members that spend one outpoint as `conflict-in-package`, and no member
  can replace or evict another member, including a TRUC sibling or a descendant
  of a replaced parent. A failed package removes every member and restores only
  the transactions the members replaced outside the package.
