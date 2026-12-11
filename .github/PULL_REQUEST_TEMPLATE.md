<!-- Pull requests must follow this template. Keep all context in this description and in commits; comments are not a discussion channel, and off-topic comments are hidden. -->

## Summary

<!-- What problem does this solve, and what changed? Link the issue: Closes #123. Docs, typo and translation fixes do not need an issue. -->

## Type of change

- [ ] Bug fix
- [ ] Feature (discussed in an issue first)
- [ ] Documentation or translation
- [ ] Refactor, test or tooling

## Scope and non-goals

<!-- Keep the PR focused. What does it intentionally not address? -->

## Verification

Paste exact results; do not tick a box for a check you did not run.

- [ ] `npm test`
- [ ] `npm run check`
- [ ] `npm run lint`
- [ ] `npm run build`
- [ ] `cargo fmt --check --manifest-path src-tauri/Cargo.toml`
- [ ] `cargo clippy --locked --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`
- [ ] `cargo test --locked --manifest-path src-tauri/Cargo.toml`
- [ ] Tests were written first (red, then green), or I explain below why none apply.

```text
<!-- command output summary -->
```

## Checklist

- [ ] Commits follow [Conventional Commits](https://www.conventionalcommits.org/).
- [ ] New user-visible strings use `tr(en, es)` in both languages.
- [ ] Docs updated (README, USER_GUIDE, ARCHITECTURE) and `CHANGELOG.md` has an entry under **Unreleased**.
- [ ] New or changed Tauri commands are registered in `lib.rs`, listed in `src/lib/commands.ts`, wrapped in `api.ts`, mocked in `mock.ts` and listed in the command table of `docs/ARCHITECTURE.md`.
- [ ] Non-idempotent server operations (move, delete, append) use `with_session_once`.
- [ ] No `#[allow]`, `svelte-ignore` or `eslint-disable` without a one-line reason on the same line.
- [ ] No credentials, tokens, personal addresses or mailbox content appear in code, fixtures, logs or screenshots.
- [ ] Keyboard, screen-reader, contrast and focus impacts were considered where relevant.
- [ ] License notices and third-party attribution are preserved.

## Security impact

<!-- Required when touching credentials, OAuth, the sanitizer or HTML rendering, mailbox content, file writes, the updater or network destinations. State assets and trust boundaries affected, abuse cases (including malicious inbound email), fail-closed behavior, and data read, written or transmitted. Write "None" otherwise. -->

## Notes for reviewers

<!-- Point to the highest-risk decision first and note follow-up work. Screenshots (with throwaway data) help for UI changes. -->
