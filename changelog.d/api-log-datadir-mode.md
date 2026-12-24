Security

- **A new datadir is owner-only when `--api-log` is inside it.** The API log
  was opened first and created the directory at the umask mode, usually `0755`.
  The node then took it for an existing directory and left the mode alone. A
  datadir already created this way keeps its mode: run `chmod 700` on it.
