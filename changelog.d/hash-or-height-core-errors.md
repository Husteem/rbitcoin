Fixed

- **`getblockstats` and `gettxoutsetinfo` read `hash_or_height` the way Core
  v32.1 does.** Both methods share one parser. A string that is not 64
  characters is `-8` `hash_or_height must be of length 64 (not N, for 'X')`,
  and a 64-character string with a non-hex character is `-8`
  `hash_or_height must be hexadecimal string (not 'X')`. A `0x` prefix is
  not stripped. A bool, null, array, or object is Core's `-3` type error,
  and a number that is not an `int` is `-1` `JSON integer out of range`.
  `getblockstats` checks the `stats` type before `hash_or_height` and the
  stat names after it, with Core's `-3` sentences. `gettxoutsetinfo`
  rejects `use_index=false` with a `hash_or_height`, and a known block off
  the best chain is `-32603` `Unable to read UTXO set`.
