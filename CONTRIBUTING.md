# Contributing to Mindy

Mindy is an early, open-source (MPL-2.0) desktop email client built with Rust, Tauri 2, and Svelte 5. Issues, evidence, and user problems are welcome.

## Issue-first governance

- Start proposed work with a public issue unless it concerns a security vulnerability.
- Code implementation requires a linked issue that a maintainer has labeled `approved-for-implementation`.
- Follow the scope authorized in that issue. Unsolicited or unscoped code pull requests may be closed.
- Only maintainers merge changes into the canonical repository.
- Never report a security vulnerability in a public issue. Follow [SECURITY.md](docs/SECURITY.md#reporting-a-vulnerability).

## Development setup

- Rust (stable) and Node.js 20+.
- [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your platform.
- **Windows:** Visual Studio Build Tools with the C++ (MSVC) workload. Git Bash's `link` shadows the MSVC linker, so run cargo and Tauri through `build-env.cmd` (for example `build-env.cmd npm run tauri dev`) or from PowerShell.

| Command | Purpose |
|---|---|
| `npm install` | Install frontend dependencies |
| `npm run tauri dev` | Run the app in development mode |
| `cargo test --manifest-path src-tauri/Cargo.toml` | Backend tests |
| `npm run check` | Svelte and TypeScript checks |
| `npm run build` | Build the frontend |

Gmail sign-in setup is described in the [README](README.md#development).

## Before proposing work

1. Read the [overview](README.md), [product](docs/PRODUCT.md), [design](DESIGN.md), [architecture](docs/ARCHITECTURE.md), [security](docs/SECURITY.md), [roadmap](docs/ROADMAP.md), and [open-source model](docs/OPEN_SOURCE.md).
2. Open or join an issue to agree on scope first.
3. State what is decided, planned, deferred, and unknown.

## Scope rules

- Reject feature bloat that does not serve the MVP jobs in [PRODUCT.md](docs/PRODUCT.md).
- Keep Mindy always-online: no local message storage without an accepted design.
- No telemetry.
- Do not copy proprietary assets from other mail clients.
- Keep technical artifacts and issues in professional English.
- Participate respectfully; critique ideas and evidence, not people.

## Contribution license

Contributions are provided under [MPL-2.0](LICENSE) unless a path states another compatible license. There is no CLA. See the [open-source model](docs/OPEN_SOURCE.md). This is not legal advice.

## Security-sensitive changes

Changes touching credentials, OAuth, HTML rendering, mailbox content, file writes, or network destinations must state:

- Assets and trust boundaries affected.
- Abuse cases, including malicious inbound email.
- Fail-closed behavior.
- Data read, written, or transmitted.
- Tests proving the invariants in [SECURITY.md](docs/SECURITY.md).

## Testing expectations

Add tests at the lowest useful layer (Rust unit tests for backend logic). Run `cargo test`, `npm run check`, and `npm run build` before opening a pull request. Do not claim checks ran unless they did.

## Commits and pull requests

- Keep commits reviewable, with tests and docs beside the behavior.
- Use concise conventional subjects, such as `fix: retry list after reconnect`.
- Keep pull requests focused on one change; link the approved issue.
- Explain intent, scope, security impact, and verification.
- Avoid generated churn and unrelated formatting.
- Do not add AI attribution or `Co-authored-by` trailers.

## Documentation ownership

| Change | Canonical document |
|---|---|
| Users, scope, limits | [PRODUCT.md](docs/PRODUCT.md) |
| Modules, commands, data flow | [ARCHITECTURE.md](docs/ARCHITECTURE.md) |
| Threats, invariants, disclosure | [SECURITY.md](docs/SECURITY.md) |
| Sequence and deferrals | [ROADMAP.md](docs/ROADMAP.md) |
| Project summary | [README.md](README.md) |
| Visual identity and accessibility | [DESIGN.md](DESIGN.md) |
| Contribution practice | This file |
