Fixed

- **The NixOS module keeps backslashes and newlines in option values.** systemd
  reads escapes inside quotes, so `\n` in `alertNotify` reached the node as a
  newline (#2831).
- **`inhibitSuspend` in the NixOS module lets the service user block suspend.**
  logind asks polkit, whose default wants an administrator for a caller without a
  login session. The module adds a rule for that user (#2831).
- **A release SBOM names the version it was built from** instead of 0.1.0 (#2831).
