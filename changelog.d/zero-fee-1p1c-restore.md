Fixed

- **A 0-fee transaction no longer replaces another 0-fee transaction.** Non-zero replace-by-fee-rate checks are unchanged. When a package child fails after its parent replaced a conflict, that conflict is put back and its relay and scripthash rows match the pool.
