Fixed

- **The address index no longer loses payments.** Three faults left a payment out of address history for good, with no error. A disk fault just after a block became the tip could skip that block, and later blocks were then indexed past it. Payments in blocks that connected while the index was being built could be missed. After about 430 million new scripts at the tip, a seal of the overflow index overwrote the filter of an earlier one, which hid the scripts in it. Rebuild the index with `RBITCOIN_SH_FORCE_REBUILD=1` if you suspect it has a gap.
