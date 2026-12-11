# Contributing to Mindy

Thank you for your interest! Mindy is an open-source (MIT) desktop email client built with Rust, Tauri 2 and Svelte 5, and **collaboration is genuinely welcome**: code, tests, translations, documentation, bug reports with good evidence, testing against real mail servers on macOS and Linux, and design feedback.

By participating you agree to follow the [Code of Conduct](CODE_OF_CONDUCT.md). Security vulnerabilities must be reported privately; see [SECURITY.md](SECURITY.md).

## How we communicate

Mindy is open source and welcomes issues and pull requests, but they follow a format:

- **Issues** are opened only through the [bug report and feature request forms](https://github.com/xmasdv/mindy/issues/new/choose). Blank issues are disabled.
- **Pull requests** follow the [pull request template](.github/PULL_REQUEST_TEMPLATE.md) and need maintainer review before merging.
- **Comments are not a discussion forum.** Put everything a maintainer needs in the issue or pull request itself; to add information, edit your own issue or push commits to your pull request. Do not post "+1", "any update?", promotions, links to unrelated downloads or off-topic remarks.
- Maintainers hide or delete comments that are off-topic, spam, abusive or potentially malicious (for example links to binaries or requests for credentials), lock conversations when needed, and block repeat offenders, as described in the [Code of Conduct](CODE_OF_CONDUCT.md).
- There are no Discussions or Wiki. Documentation lives in [`docs/`](docs/).

Maintainers answer through labels instead of conversation threads:

| Label | Meaning |
|---|---|
| `needs-triage` | New, not reviewed yet |
| `needs-info` | The form is incomplete: edit the issue to add the missing details |
| `needs-research` | Needs more evidence or investigation |
| `accepted` | In scope; may be scheduled |
| `approved-for-implementation` | Scope agreed; a pull request is welcome |
| `good first issue`, `help wanted` | Approved work open to contributors |
| `duplicate` | Closed into an existing issue |
| `declined` | Outside Mindy's scope (see [docs/PRODUCT.md](docs/PRODUCT.md)) |

## Ways to contribute

| You want to... | Do this |
|---|---|
| Report a bug | [Open a bug report](https://github.com/xmasdv/mindy/issues/new/choose) with redacted evidence |
| Suggest a feature | Open a feature request that starts from the user problem |
| Fix a typo or improve docs | Send a pull request directly, no issue needed |
| Add or fix a translation | See [docs/TRANSLATING.md](docs/TRANSLATING.md); a direct pull request is fine |
| Fix a small, clear bug | Open a bug report (or link the existing one), then send a pull request |
| Build something larger | Open an issue first so scope and design are agreed before you invest time |
| Test on macOS or Linux | Build from source, try the [user guide](docs/USER_GUIDE.md) flows and report results |

## Good first contributions

Look for issues labeled [`good first issue`](https://github.com/xmasdv/mindy/labels/good%20first%20issue) and [`help wanted`](https://github.com/xmasdv/mindy/labels/help%20wanted). Ideas that are always useful:

- Screenshots for the README (light and dark themes, composer, settings), made with a throwaway account. Never include real mail.
- Wording fixes in either language of a `tr("English", "Español")` string.
- Missing unit tests for pure helpers (for example in `src/lib/*.ts` or the Rust modules `paging.rs`, `compose.rs`, `css.rs`).
- Documentation gaps: if something confused you while setting up, fix it for the next person.
- Reproducing and narrowing a bug against a specific IMAP provider.
- Accessibility: focus order, labels, contrast, reduced motion. See [DESIGN.md](DESIGN.md).

Maintainers label an issue `good first issue` when the scope is small, the files involved are named, and the acceptance check is clear. If you maintain issues, write them that way: link the file, state the expected behavior and the command that proves it.

## How decisions are made

- Small, well-tested, in-scope changes are merged quickly.
- Larger features and anything that changes the privacy model (local storage, new network destinations, telemetry) need an issue and maintainer agreement first. A pull request that skips this may be asked to wait or be closed, not because it is unwelcome but to avoid wasted work.
- Maintainers merge into the canonical repository; [CODEOWNERS](.github/CODEOWNERS) requests review automatically.
- Mindy is intentionally focused. Proposals are judged against [docs/PRODUCT.md](docs/PRODUCT.md): does it serve a person managing several mailboxes without adding bloat?

## Project principles

- **Always online.** Every mailbox operation goes to the IMAP server. Full message bodies and attachments are never written to disk; only headers and a short preview in the optional encrypted header index. Any other on-disk mail data needs an accepted design.
- **Private.** No telemetry, remote content blocked unless approved, secrets only in the OS credential store.
- **Fail closed.** Sanitizer or connection errors show an error, never unsanitized content.
- **Simple and maintainable.** Prefer small pure functions with tests over clever abstractions.
- Do not copy proprietary assets or code from other mail clients.

## Development setup

1. Fork and clone the repository.
2. Install the prerequisites listed in the [README](README.md#build-from-source): Rust (stable), Node.js 20+, and the [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your platform.
3. **Windows:** install Visual Studio 2022 Build Tools with the C++ (MSVC) workload. Git Bash's `link` shadows the MSVC linker, so run cargo and Tauri from PowerShell (or the *Developer PowerShell for VS 2022*), or load `vcvars64.bat` of your Build Tools in the shell first.
4. Install dependencies and start the app:

```sh
npm install
npm run tauri dev
```

`npm run dev` serves only the Svelte UI in a browser with a mock backend (`src/lib/mock.ts`), which is handy for layout and translation work but cannot exercise IMAP, SMTP, the keychain or notifications.

To test against a real server, use a **throwaway account**. For Gmail use an app password through the generic IMAP option, or provide your own OAuth client as described in the [README](README.md#enabling-google-sign-in-in-your-own-build). Never commit credentials, tokens, or mailbox content.

### Commands

| Command | Purpose |
|---|---|
| `npm install` | Install frontend dependencies |
| `npm run tauri dev` | Run the desktop app with hot reload |
| `npm run dev` | UI only in a browser (mock backend) |
| `npm test` | Frontend unit tests (Vitest) |
| `npm run check` | Svelte and TypeScript checks |
| `npm run lint` | ESLint, no warnings allowed |
| `npm run build` | Production frontend build |
| `cargo fmt --check --manifest-path src-tauri/Cargo.toml` | Rust formatting |
| `cargo clippy --locked --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` | Rust lints; warnings are errors |
| `cargo test --locked --manifest-path src-tauri/Cargo.toml` | Backend tests |
| `cargo deny --manifest-path src-tauri/Cargo.toml check advisories licenses bans sources` | Dependency advisories, licenses, duplicates and sources (needs `cargo-deny`) |
| `npm run tauri build` | Build an installer |

CI ([`ci.yml`](.github/workflows/ci.yml)) runs, on Windows, `npm ci`, `npm test`, `npm run check`, `npm run lint`, `npm run build`, `cargo fmt --check`, `cargo clippy --locked ... -D warnings` and `cargo test --locked`, plus a `cargo deny` job. A pull request must pass all of them; run the same commands locally. Do not silence a lint with `#[allow]`, `svelte-ignore` or `eslint-disable` unless the same line says why.

### Where things live

Read [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) first. In short: `src-tauri/src/` is the Rust core (IMAP, SMTP, OAuth, keychain, sanitizer), `src/` is the Svelte 5 UI, and the two talk through Tauri commands declared in `src-tauri/src/lib.rs`, implemented in the `src-tauri/src/commands/` modules (one per area) and wrapped in `src/lib/api.ts`; the command names live once in `src/lib/commands.ts` and `npm test` checks them against both sides.

## Branches and commits

- Branch from `main` with a descriptive prefix: `feat/`, `fix/`, `docs/`, `test/`, `refactor/`, `chore/` (for example `fix/imap-idle-backoff`).
- Use [Conventional Commits](https://www.conventionalcommits.org/): `type(scope): subject` in the imperative mood, no trailing period. Types in use: `feat`, `fix`, `docs`, `test`, `refactor`, `build`, `ci`, `chore`. Example scopes: `compose`, `imap`, `reader`, `folders`, `updates`, `locale`, `ui`.
- Real examples from this repository: `feat(compose): support per-account sender identities`, `fix(imap): require tagged store success before targeted expunge`, `ci(windows): exercise the installer only on disposable runners`.
- Keep commits reviewable: tests and docs live beside the behavior they cover. Mark breaking changes with `!` or a `BREAKING CHANGE:` footer.
- Avoid unrelated formatting churn and generated files.
- Do not add AI attribution or `Co-authored-by` trailers unless a human co-author actually contributed.

## Test-first expectation

For behavior changes, write the test first:

1. **Red:** add a test that describes the rule and fails for the right reason.
2. **Green:** make the smallest change that passes.
3. **Refactor:** improve clarity while tests stay green.

Guidelines:

- Test at the lowest useful layer. Backend logic gets Rust unit tests in the same module (`#[cfg(test)]`); pure UI logic lives in plain `.ts` modules with sibling `*.test.ts` files (see `shortcuts.ts`, `selection.ts`, `undo-send.ts`).
- Assert observable behavior through the public function, including error cases and that rejected input leaves stored data unchanged.
- Settings files are written atomically through `store::write_atomic`; reuse it instead of writing files inline.
- Tests must be deterministic: no real network, no real keychain (the backend has `MemoryStore` for tests), temp directories cleaned up afterward.
- When documentation or tests cannot apply (pure docs, visual tweaks), say so in the pull request and describe how you verified the change.
- Do not claim a check passed unless you ran it.

## Security-sensitive changes

Changes touching credentials, OAuth, HTML rendering, the sanitizer, mailbox content, file writes, the updater or network destinations must state in the pull request:

- Assets and trust boundaries affected.
- Abuse cases, including malicious inbound email.
- Fail-closed behavior.
- Data read, written or transmitted.
- Tests proving the invariants in [docs/SECURITY.md](docs/SECURITY.md).

Operations that must not run twice (move, delete, append to Sent) use `with_session_once`; do not route them through the retrying `with_session`. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md#session-reuse-and-reconnect).

## Translations

All user-visible text goes through `tr("English", "Español")` from `src/lib/locale.svelte.ts`. See [docs/TRANSLATING.md](docs/TRANSLATING.md) for the exact workflow, including adding a new language.

## Pull request checklist

Before requesting review, confirm:

- [ ] The change is focused and linked to an issue (or is a docs, typo or translation fix).
- [ ] Tests were added or updated first, or the PR explains why none apply.
- [ ] `npm test`, `npm run check`, `npm run lint`, `npm run build`, `cargo fmt --check --manifest-path src-tauri/Cargo.toml`, `cargo clippy --locked --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` and `cargo test --locked --manifest-path src-tauri/Cargo.toml` pass (paste the results).
- [ ] New user-visible strings use `tr(en, es)` in both languages.
- [ ] Docs are updated: README, [USER_GUIDE](docs/USER_GUIDE.md), [ARCHITECTURE](docs/ARCHITECTURE.md), [CHANGELOG](CHANGELOG.md) under **Unreleased**.
- [ ] No secrets, personal addresses or mailbox content appear in code, fixtures, logs or screenshots.
- [ ] New or changed Tauri commands are registered in `lib.rs`, listed in `src/lib/commands.ts`, wrapped in `api.ts`, mocked in `mock.ts`, and listed in the command table of `docs/ARCHITECTURE.md` (`commands.test.ts` fails when they differ). Message-addressing arguments are `MessageRef` / `FolderRef`.
- [ ] A new network destination is added to the list in `docs/SECURITY.md` and goes through `safe_http`.
- [ ] Security-sensitive changes include the statement above.

The [pull request template](.github/PULL_REQUEST_TEMPLATE.md) mirrors this list.

## Review process

A maintainer aims to respond within a few days. Expect questions rather than demands; push follow-up commits to the same branch. We squash or rebase at merge time, so do not worry about a messy intermediate history, but do keep commit messages meaningful. Be patient and kind: this is a small project.

## Documentation ownership

| Change | Canonical document |
|---|---|
| Users, scope, limits | [docs/PRODUCT.md](docs/PRODUCT.md) |
| Using the app | [docs/USER_GUIDE.md](docs/USER_GUIDE.md) |
| Modules, commands, data flow | [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) |
| Threats, invariants, disclosure | [docs/SECURITY.md](docs/SECURITY.md), [SECURITY.md](SECURITY.md) |
| Sequence and deferrals | [docs/ROADMAP.md](docs/ROADMAP.md) |
| Translations | [docs/TRANSLATING.md](docs/TRANSLATING.md) |
| Releases | [docs/RELEASING.md](docs/RELEASING.md), [docs/INSTALLER-TESTING.md](docs/INSTALLER-TESTING.md) |
| Notable changes | [CHANGELOG.md](CHANGELOG.md) |
| Project summary | [README.md](README.md) |
| Visual identity and accessibility | [DESIGN.md](DESIGN.md) |

## Contribution license

Contributions are provided under the [MIT License](LICENSE). There is no CLA. See the [open-source model](docs/OPEN_SOURCE.md). This is not legal advice.
