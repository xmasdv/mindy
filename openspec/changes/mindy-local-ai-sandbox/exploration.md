# Exploration: PR3 Independent Windows Sidecar Revision

### Current State
The current PR3 plan and implementation are patch-based and build the Windows C++ sandbox inside Thunderbird/Gecko under `comm/mail/components/mindy-ai/`. OpenSpec records 3A-3C as complete and 3D as blocked because a truthful `./mach gtest MindyAi*` receipt requires a content-bound Thunderbird native build that is too expensive for each iteration. The uncommitted code currently consists of `patches/series`, `patches/0003-mindy-local-ai-sandbox.patch`, `local-ai/tests/test_sandbox.py`, `tools/verify-mvp.py`, and OpenSpec artifacts. Python contracts pass locally: `python -m unittest local-ai.tests.test_sandbox -v` ran 18/18 OK.

The reusable core is strong: bounded request/result contracts, draft-session preview/apply semantics, cumulative Windows containment predicates, executable hash checks, authenticated bounded named-pipe frames, key-section delivery, peer PID/token/AppContainer/authentication-ID proof, and fail-closed verifier behavior. The non-reusable part is the per-iteration coupling to `moz.build`, Thunderbird gtests, and patch correspondence as the primary build/test path.

### Affected Areas
- `openspec/changes/mindy-local-ai-sandbox/proposal.md` — must revise scope from in-tree Gecko native implementation to an optional local sidecar plus thin Thunderbird seam.
- `openspec/changes/mindy-local-ai-sandbox/specs/local-draft-sandbox/spec.md` — must add binary provenance/version binding, executable discovery, rollback, release gating, and sidecar/Thunderbird boundary requirements.
- `openspec/changes/mindy-local-ai-sandbox/design.md` — must replace `moz.build`/`mach gtest` as the primary iteration model with independently buildable sidecar architecture and CI layers.
- `openspec/changes/mindy-local-ai-sandbox/tasks.md` — must preserve completed 3A-3C evidence while reforecasting new review slices under 400 changed lines.
- `openspec/changes/mindy-local-ai-sandbox/apply-progress.md` — should remain audit evidence; append supersession notes rather than rewrite completed claims.
- `patches/0003-mindy-local-ai-sandbox.patch` — reusable as source material, but its in-tree wiring/tests should be discarded or demoted to milestone proof.
- `local-ai/tests/test_sandbox.py` — reusable as contract coverage; adapt paths/expectations to standalone sidecar files and receipt schema.
- `tools/verify-mvp.py` — adaptable; replace `./mach gtest MindyAi*` as the routine native command with sidecar build/test receipt, leaving full Thunderbird build as a milestone gate.
- future `sidecar/windows/...` — new independent C++ sidecar project and tests.
- future thin Thunderbird patch — launch/discovery/version/IPC/lifecycle seam only; no model runtime, mailbox access, or draft mutation below explicit Apply.

### Approaches
1. **Standalone CMake C++ sidecar** — move/reuse the current Win32 C++ broker, protocol, draft-session, IPC, worker, and tests into a repository-owned sidecar project built by Visual Studio Build Tools on GitHub-hosted Windows runners.
   - Pros: minimum rewrite; preserves exact Windows security API fidelity; fits free `windows-latest` runners; deterministic with pinned CMake + MSVC/Windows SDK; packaging can emit a versioned executable plus manifest/hash receipt; tests can run without libxul.
   - Cons: requires refactoring Gecko/gtest assumptions to sidecar-owned tests; later Thunderbird adapter still needs milestone proof.
   - Effort: Medium.

2. **MSBuild/vcxproj C++ sidecar** — keep C++ and author Visual Studio project files directly.
   - Pros: native Windows tooling; low runtime risk; no extra language runtime.
   - Cons: more verbose project metadata, harder cross-tool reproducibility, poorer future portability than CMake, and no meaningful security advantage.
   - Effort: Medium.

3. **Rust sidecar** — rewrite broker/IPC/containment in Rust using Windows bindings.
   - Pros: memory-safety benefits and strong packaging story.
   - Cons: largest rewrite; highest risk of subtly changing AppContainer/restricted-token/job/DACL behavior; requires revalidating all already-proven Win32 calls; slower path to PR3.
   - Effort: High.

### Recommendation
Amend the existing `mindy-local-ai-sandbox` change in place and mark the architecture revision as superseding the old in-tree build plan. Do not create a new OpenSpec change: the product capability and trust boundary are unchanged, and completed 3A-3C evidence remains valuable audit history. The proposal/spec/design/tasks should explicitly state that prior in-tree Gecko build evidence is preserved but no longer the iteration prerequisite.

Use a standalone CMake C++ sidecar. Keep the sidecar local-only, optional, draft-only, and fail-closed. Reuse 3A protocol/session code nearly verbatim; adapt 3B/3C broker and IPC code into sidecar-owned Windows libraries/tests; discard `moz.build`/Thunderbird gtest wiring as routine CI; defer full Thunderbird native compilation to a milestone proof.

Thin Thunderbird boundary:
- executable discovery: resolve only an installed/packaged sidecar path from a trusted application location or explicit developer override; reject reparse/untrusted paths;
- version binding: Thunderbird-side manifest pins sidecar protocol version, product version, SHA-256, and sources/build receipt identity;
- launch: Thunderbird creates bounded request/session state and launches one sidecar operation, passing only selected plaintext/exemplars and per-launch IPC/key material;
- IPC: keep authenticated bounded named-pipe frames, peer verification, request ID/nonce/draft revision/generation correlation, and preview-only result acceptance;
- lifecycle: timeout/cancel/crash invalidates before pipe/process cleanup; late output ignored;
- packaging/update/signing seams: unsigned dev builds allowed only under dev policy; release builds require a signed sidecar or explicit future signing gate, hash/version match, rollback to previous known-good binary, and fail-closed mismatch behavior.

CI layers:
- PR routine: GitHub Actions `windows-latest` CMake configure/build/test for the sidecar, Python contract tests, verifier receipt validation, and artifact hash/manifest generation; keep under free runner constraints by avoiding Gecko checkout/build.
- Contract routine: Python tests assert source layout, threat case coverage, receipt schema, binary hash/version binding, and fail-closed missing/stale receipt.
- Thunderbird integration routine: static/contract tests for the thin patch plus artifact-build/applicability checks where valid.
- Milestone gate: full Thunderbird native build/gtest proves integration before release or milestone claim, but is not required for each review iteration.

Review forecast under the feature-branch-chain strategy:
1. Sidecar project skeleton + CI smoke + receipt schema (<=400 lines).
2. Protocol and draft-session port with unit tests (<=400 lines).
3. Windows containment broker port with adversarial tests (<=400 lines).
4. Authenticated IPC/lifecycle port with tests (<=400 lines).
5. Thin Thunderbird discovery/launch seam and packaging manifest checks (<=400 lines).
6. Verifier/release-gating/rollback documentation and milestone proof hooks (<=400 lines).

Proposal/spec/design/tasks updates must call out: independent sidecar build, free-runner CI, binary provenance/hash/version binding, signing seam, rollback behavior, release gating, no cloud processing, no mailbox access, and full Thunderbird build as milestone proof only.

### Risks
- Refactoring out of `moz.build` can accidentally weaken Windows token/AppContainer/DACL/IPC semantics; sidecar tests must stay behavioral, not string-only.
- Thin Thunderbird launch code can become a trust-boundary expansion if it owns too much policy; keep it limited to discovery, manifest verification, launch, IPC, lifecycle, preview, and explicit Apply.
- Unsigned dev binaries can create provenance ambiguity; require hash/version binding now and leave a mandatory signing gate before release.
- Artifact-based CI can produce false confidence if the milestone Thunderbird proof is forgotten; make release gating fail without a recorded milestone receipt.

### Ready for Proposal
Yes. The approved product direction is sufficient: amend the existing change in place, preserve audit evidence, and update proposal/spec/design/tasks to make the independent CMake C++ Windows sidecar the primary implementation path with thin Thunderbird integration and deferred full-build milestone proof.
