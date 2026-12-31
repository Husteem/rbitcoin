Fixed

- **Rate limiting for repeated peer/client log lines is now process-wide** instead of per-thread, and now covers P2P inbound rejections and malformed/unknown SV2 session frames.
- **Logger output escapes C1 control characters (`U+0080..=U+009F`)** in addition to ASCII C0/DEL.
- **Removed remaining direct stderr prints in `rbitcoin-store` and `rbitcoin-query`.** A future-tip startup error is printed once on stderr, at any `--log-level`, instead of twice, the `--tor-control-password` warning is deferred until after logger initialization, and mempool dump/import failures and unpunished-peer notices are now `WARN`.
