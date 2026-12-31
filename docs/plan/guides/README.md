# Implementation guides

[Plan](../README.md) · [Cards](../work/06-updates.md) · [Scenarios](../13-scenarios.md)

A **card** says what must be true. A **guide** says exactly how to get there: which file to apply, which command to run, what you should see, and when to stop. Guides are written so that a cheaper or low-effort model can do the work.

**Rule: do not start a card in low-effort mode without a ready guide.** If the table says "guide needed", write the guide first in a stronger session.

| Card | Guide | State |
|---|---|---|
| S27 | [S27.md](S27.md) | **Done** ([S27-06](../evidence.md#s27-06--focus-defect-fixed-s27-done)). |
| S27.a | [S27.a.md](S27.a.md) | Done, see [S27-08](../evidence.md#s27-08--both-defects-fixed-s27a-done). |
| S27.d | [S27.d.md](S27.d.md) | Done, see [S27-10](../evidence.md#s27-10--changed-portable-apps-open-again-s27d-done). |
| S27.b | [S27.b.md](S27.b.md) | Done. `v0.1.1` published. |
| S27.c | [S27.c.md](S27.c.md) | Done. |
| S28.a | [S28.a.md](S28.a.md) | Done, see [S28-02](../evidence.md#s28-02--s28a-done). |
| S29 | [S29.md](S29.md) | Built, see [S29-02](../evidence.md#s29-02--s29-built-hosted-ci-open). Hosted CI still to run. |
| S28.b | [S28.b.md](S28.b.md) | **Ready.** Replayed on a clean copy, see [S28-03](../evidence.md#s28-03--s28b-guide-written-and-replayed). |
| S29.a and later | none | **Guide needed**, one card ahead. Facts for S29.a are at the end of the S28.b guide. |

Later guides are not written early on purpose: each card moves and changes the code the next guide must quote.

## Rules while following a guide

1. Do the steps in order. Do not skip, merge or improve them.
2. Run every command from the project root. Compare the result with **Expected**.
3. If a result differs, **stop**. Do not edit a test to make it pass, add `#[allow(...)]`, delete a check, or use `--force`. Write down the command, the output and the step number in [AGENT_CONTEXT.md](../../../AGENT_CONTEXT.md), then ask.
4. Do not rename, reformat or clean up anything the step does not mention.
5. Never run host package changes (`apt install`, `dnf`, `pacman -U`) on the development machine. Use a disposable machine.
6. Commit each step with the message given. Do not push and do not tag unless the owner asks.
7. A check you did not run is recorded as **not run**. Never write "pass" for it.

## Commands used by every guide

Set up the shell once per session:

```sh
export PATH="$HOME/.cargo/bin:$HOME/.laravel/bin:$HOME/.local/opt/node/bin:$PATH"
export PKG_CONFIG_PATH="$HOME/.cache/aio-s23/flatpak-libs"
export LIBRARY_PATH="$HOME/.cache/aio-s23/flatpak-libs"
test -f .env || cp .env.example .env
```

**Fast check**, after each step:

```sh
cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --no-run && sync
cargo test --locked --no-fail-fast 2>&1 | tee /tmp/aio-test.log | grep -E '^test .*FAILED|^error'
awk '/^test result/ {p+=$4; f+=$6; i+=$8} END {print p " passed, " f " failed, " i " ignored"}' /tmp/aio-test.log
```

**Failures that can come from the machine and not from the change:** `timed out waiting for a database connection` and `database is locked` (a busy disk; `sync` above lets it settle), and `in_use` in `tests/installations.rs` (a known defect). If **every** failure has one of these messages, wait a minute and run the fast check once more. Record both results. Continue only if the second run shows the expected totals. Stop at any other failure.

**Full check**, before a card is finished:

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --all-targets --features flatpak -- -D warnings
cargo test --locked
cargo test --locked --features flatpak --test flatpak
npm run types:check && npm run check && npm run build
```

Expected test totals. Run them as a normal user, not as root: three tests check folder permissions and mount flags that behave differently for root or inside a container.

| After | Passed | Failed | Ignored |
|---|---|---|---|
| Start (`0a532cf`) | 238 | 0 | 70 |
| S27.a step 1 | 239 | 0 | 70 |
| S27.a step 2 | 241 | 0 | 70 |
| S27.a steps 3 and 4 | 253 | 0 | 71 |
| S27.a finished, with the Fedora fix | 254 | 0 | 71 |
| S27.d step 1 | 260 | 0 | 71 |
| S27.d step 3 | 263 | 0 | 71 |
| S27.c, as the guide was written | 263 | 0 | 71 |
| `v0.1.1` and S27.c as finished | 279 | 0 | 72 |
| S28.a step 1 | 280 | 0 | 72 |
| S28.a steps 2 and 3 | 293 | 0 | 72 |
| S29, all steps | 293 | 0 | 72 |
| S28.b step 1 | 293 | 0 | 72 |
| S28.b step 2 | 303 | 0 | 73 |
| S28.b step 3 | 304 | 0 | 73 |

## Applying a patch

The files in [`patches/`](patches) are complete, tested changes. S27 patches were made against `0a532cf`, S28.a patches against `9159e6d`, S29 patches against `ed90e43`, S28.b patches against `de91c02`. They are applied in the order the guides give.

```sh
P=docs/plan/guides/patches/NAME.patch
git apply --check "$P" && git apply --index "$P" && git diff --cached --stat
```

- `git apply --check` prints nothing: good, continue.
- It prints an error: someone changed the same lines. Try `git apply --3way "$P"`. If that leaves conflict markers, run `git restore --staged --worktree src tests resources` **only if you had no other changes there**, then stop and report which file conflicts.
- Do not open a large patch in full. Each guide has a map of what changed and why.

## Writing the next guide

1. Start only after the previous card is finished and committed.
2. Build and test the change in a scratch copy first. Quote only code that compiled and passed.
3. Use this outline: **Before you start** (commands and expected results), **Steps** (goal, files, exact change, test, command, expected, commit message), **Do not**, **If it goes wrong**, **Finish** (gate, ledger, handoff).
4. Keep each step small enough to check with one command.
5. Update the table above and link the guide from the card.
