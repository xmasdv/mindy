# Windows installer smoke check

Run **Installer smoke check** manually from the Actions tab at the desired ref. The job checks out that ref, builds an unsigned NSIS installer without release publication or application credentials, and runs on a disposable GitHub-hosted `windows-latest` runner. The log records the checkout commit SHA, installer SHA256, and whether the installed executable produced a window. The workflow uploads the unsigned installer as the `mindy-preview-installer` artifact (kept 7 days) for manual testing on a disposable machine; it never publishes a release.

`scripts/Test-PreviewInstaller.ps1 -ArtifactPath <installer.exe>` accepts an explicit artifact path and refuses to install unless the environment identifies a GitHub-hosted Windows `workflow_dispatch` runner. These environment variables can be spoofed; the guard prevents accidents, not malicious invocation. Never spoof them to install on a personal machine or a persistent/self-hosted runner. The job must run on a fresh disposable runner: NSIS also writes per-user registry entries, and the application may write settings. No mailbox or credentials are needed.

The cached generated Tauri NSIS template at `src-tauri/target/release/nsis/x64/installer.nsi` was inspected: it recognizes `/NS`, honors the NSIS `/D=` install directory, and starts the app automatically in silent mode only when `/R` is supplied. The script uses `/S /NS /D=<runner-temp-path>` (with `/D=` last), then starts the installed executable itself and stops only that process. The template and its supported flags should be rechecked when upgrading Tauri. The runner is discarded rather than uninstalling.

A window handle proves only startup, not mail functionality, rendering correctness, or online-only mailbox behavior. A real Windows runner must execute the workflow to establish actual install and launch results; separate isolated-mailbox testing is needed for mail operations and S4.

## Related documents

[Releasing](RELEASING.md) | [Architecture](ARCHITECTURE.md) | [Contributing](../CONTRIBUTING.md) | [Overview](../README.md)
