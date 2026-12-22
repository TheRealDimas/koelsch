# Contributing

The most useful contribution is a problem you can reproduce and a change someone else can verify. A good report, an independent test, or confirmation that a bug is fixed on the latest release can save as much review time as a patch.

Read [CONTRIBUTING.md](https://github.com/TheRealDimas/koelsch/blob/main/CONTRIBUTING.md), [AGENTS.md](https://github.com/TheRealDimas/koelsch/blob/main/AGENTS.md) and the [pull request template](https://github.com/TheRealDimas/koelsch/blob/main/.github/pull_request_template.md) before you propose a change.

## Before you write code

- Search open issues and pull requests. If someone has a fix, test it and share the result on that thread.
- Report bugs with the version, setup and minimum reproduction. Remove personal paths and identifying data from evidence.
- Never upload saves, proprietary game content, caches or unredacted dumps.
- Small, obvious bug fixes can go straight to a pull request. For larger changes, link the report or discussion.
- For new features, substantial design changes and platform support, agree on scope with a maintainer first and link that decision.
- A measured regression counts as a bug.

## One problem per pull request

- Include every part needed for that fix, including configuration, translations and recovery paths.
- Split unrelated cleanup.
- Credit the original author and link the source when adapting other work. Maintain attribution and license notices even if the original pull request is replaced.
- Use the pull request template for drafts too. Give the steps that failed before, expected behavior, what you observed afterward and what remains untested. A passing test count alone leaves the reviewer guessing.

### Evidence for specific changes

- **UI changes:** attach before and after screenshots, or a short recording for motion and timing. Keep these out of the repository.
- **Graphics and performance:** give the GPU, driver, scene, settings, measurement method, cache state and invalidation. Distinguish a shader validation result from a visible fix. Follow [Measuring a performance change](https://github.com/TheRealDimas/koelsch/blob/main/docs/development/performance.md) and [Visual regression checks](https://github.com/TheRealDimas/koelsch/blob/main/docs/visual-regression.md).
- **Crashes, input and saves:** give a reproduction and the negative case that must continue to work. Use synthetic save data.
- **Shader or release work:** state cache impact and verify a separate warm restart for release. See [Shader preparation and cache reuse](https://github.com/TheRealDimas/koelsch/blob/main/docs/development/shader-cache.md).

## Verification

Run the [targeted checks](https://github.com/TheRealDimas/koelsch/blob/main/docs/development/testing.md) that exercise the changed paths, and say which checks or hardware were unavailable.

| Change | Check |
| --- | --- |
| One runtime area | `cargo test --locked -p larp-gpu --lib <filter>` (confirm the filter runs tests in the target checkout) |
| Runtime and CLI | `.\scripts\check.ps1 -Scope Runtime` |
| Launcher | `.\scripts\check.ps1 -Scope Launcher` |
| Packaging | `.\scripts\tests\build-release.ps1` |
| Agent workflows | `node --test scripts/tests/pr-*.test.mjs evals/*.test.mjs` with Node 24 |
| Integrated candidate | `.\scripts\check.ps1` plus packaging and relevant hardware checks |

Also:

- Use the pinned toolchain and locked dependencies. Add `--offline` when dependencies are available.
- Keep separate Cargo targets per checkout and check new files separately from tracked diffs.
- For a user-facing change, walk the real interaction when authorized. Use an isolated test profile.
- For saves, preserve the previous committed version across injected failure and shutdown.
- Use `node scripts/regressions.mjs <files>` to find regression tests and scoped Cargo commands for changed files.
- Hardware-specific tests are documented in [Hardware and ignored runtime checks](https://github.com/TheRealDimas/koelsch/blob/main/docs/development/hardware-checks.md).

## AI disclosure

KOELSCH accepts work from any model. You own the result. End every pull request, including drafts, with a visible `## AI Disclosure` section outside any HTML comment.

If you used AI, identify the implementation model and harness, including delegates that wrote code. Separate review assistance. Use the name the tool actually reports. Never infer authorship from style.

```markdown
## AI Disclosure

- Implementation: GPT-6.3 Astra via Codex
- Review: Claude Opus 5.5 via OpenCode
```

For work with no AI assistance, use:

```markdown
## AI Disclosure

No AI assistance used.
```

Additional rules:

- Repeat the implementation and review bullets for each model involved.
- For AI review of human code, use `- Implementation: Human` with a review line.
- If your tool hides the model, write `Unknown model via Codex` with your actual harness.
- Omit unused review lines.
- An optional `- Human verification: ...` bullet records only checks a person performed. Put automated checks under How to verify.

Disclosure is self-reported. The offline checks in `evals/` exercise formatting with examples. No pull request limits, size labels or automatic disclosure checks are active.

## Hardware coverage and data safety

- Supported hardware coverage is NVIDIA RTX and AMD RX 6000+ with at least 8 GB VRAM. Describe the supported portion of a mixed change and identify hardware you could not verify.
- Keep personal settings, game files, private reports, dumps, saves and caches out of commits and packages. Use isolated fixtures.
- Never replace a running installation or interrupt a player's session.
- Use "the game" or "the title" in public prose. Do not expose local paths, private reports or unpublished build details.
- Keep the repository licensed work consistent with GPL-3.0 and upstream notices. Publish each binary release with equivalent access to the complete corresponding source for that exact build.

## Agent workflow resources

- [How we use agents](https://github.com/TheRealDimas/koelsch/blob/main/docs/development/agents.md)
- [Offline agent checks](https://github.com/TheRealDimas/koelsch/blob/main/evals/README.md)
- [Regression index](https://github.com/TheRealDimas/koelsch/blob/main/docs/development/regressions.md)
- [Engineering lessons](https://github.com/TheRealDimas/koelsch/blob/main/docs/engineering/lessons.md)

## Next steps

- [Building from Source](Building-from-Source)
- [Architecture](Architecture)
- [Troubleshooting](Troubleshooting)
