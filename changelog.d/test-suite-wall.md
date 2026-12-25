Fixed

- **A testnet header batch that competes with the stored chain is checked
  against its own headers' difficulty.** The minimum-difficulty walk back could
  read a retarget from the stored chain at a height the batch itself covers,
  and refuse the batch. A walk that reaches below the batch still reads the
  stored chain there. The walk also reads each stored header once per batch,
  where it read every ancestor again for every header.
- **A stop no longer waits for idle index and confirm writers.** Each could add
  up to 200 ms.
- **`gettxoutsetinfo` no longer inverts one.** The MuHash digest divided by the
  product of removed coins. The scan never removes a coin, so each call did
  about 6,100 multiplications of 3072-bit numbers for nothing.
