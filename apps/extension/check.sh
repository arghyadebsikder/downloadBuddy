#!/bin/sh
# prepare + typecheck + unit tests
cd "$(dirname "$0")" || exit 1
pnpm exec wxt prepare 2>&1 | tail -3
pnpm exec tsc --noEmit 2>&1 | head -30
pnpm test 2>&1 | grep -E "Tests|FAIL|Error" | head
