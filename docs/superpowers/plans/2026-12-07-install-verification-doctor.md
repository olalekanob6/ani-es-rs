# Installation verification and doctor implementation plan

**Goal** — Verify that Windows x64 and Linux x86_64 can install from GitHub Releases, and expose an actionable dependency diagnostic.

- [x] Windows release verification. Add a Windows integration script and a manually runnable Windows workflow. Install into a temporary directory, exercise the production download and checksum code, verify the installed executable through PATH and check cleanup.
- [x] Dependency diagnostic. Implement `ani-es-rs doctor` using the existing dependency lookup where practical. Show whether mpv and fzf are present, explain which is required for playback and which is optional, and give platform-specific guidance. Verify that doctor runs independently of playback, providers and configuration.
- [x] Linux release verification. Add a Bash smoke script that installs the release in a temporary directory, checks the executable and verifies cleanup. Wire it into the same release smoke workflow after both scripts are ready.
- [x] Integration. Review the combined diff, document how to run the smoke checks and doctor, and run Rust checks and the tests available locally. Report live Windows verification separately from any local or mocked checks. La documentación de instalación, smoke checks y doctor está en `README_INSTALL.md`; la verificación real de Windows corresponde a GitHub Actions.

The Windows check against the published asset requires a Windows runner. Run it from the feature branch when authorized or from GitHub Actions after integration.
