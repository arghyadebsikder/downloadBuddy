#!/bin/sh
# Every automated check that does not need a browser: Rust tests, type checks, UI and extension tests.
cd "$(dirname "$0")/.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"
cargo test --workspace 2>&1 | grep -E "^test result|FAILED|failed|panicked|error(\[|:)"
(cd apps/desktop && pnpm exec tsc --noEmit && pnpm test 2>&1 | grep -E "Tests|FAIL")
(cd apps/extension && pnpm exec tsc --noEmit && pnpm test 2>&1 | grep -E "Tests|FAIL")
