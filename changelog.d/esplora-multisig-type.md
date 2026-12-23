Fixed

- **Esplora finds bare multisig as Core does.** `scriptpubkey_type` was
  `multisig` for any unrecognized script whose last byte is `0xae` or `0xaf`,
  such as about 1 in 128 P2MR outputs. It now uses the check JSON-RPC `type`
  uses, so those scripts are `unknown`.
