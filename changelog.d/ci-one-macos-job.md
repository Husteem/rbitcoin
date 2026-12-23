Changed

- **CI runs both macOS checks on one runner.** The separate optional
  `macos-test` job is folded into the required `macos` job. That job builds
  the workspace suite once with `--features skip-flushes`, runs
  `./scripts/ci-os-smoke.sh` from those binaries on real disk, then points
  `TMPDIR` at a ram disk and runs the suite. One runner
  acquisition now covers both checks, and the workspace suite gates PRs with
  the required `macos` check.
