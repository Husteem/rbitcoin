Fixed

- **`reconsiderblock` leaves other rejected branches rejected.** It also
  cleared the mark on a branch that only shared a parent with the named
  block, and the node could switch to it. It now clears the block, its
  ancestors and its descendants, as Core does. An unknown hash answers `-5`
  instead of `-1` (#2825, #2828).
- **`invalidateblock` of genesis changes nothing.** It marked every block
  invalid and disconnected the chain. It now answers null and leaves the
  chain alone, as Core does (#2825).
