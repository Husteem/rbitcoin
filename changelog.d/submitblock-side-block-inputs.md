Changed

- **`submitblock` answers `inconclusive` for a side block with bad inputs, as
  in Core.** Inputs are checked only when a block would connect. 0.10 checked
  them first if the parent was on the best chain, and gave the reject reason
  (#2763).
