# Contributing

Bug reports and pull requests are welcome. Contributions are accepted under [GPL-3.0](LICENSE).

- A bug report needs the version, the system, the browser if the extension is involved, and the
  steps. A public test link helps a lot; remove anything private from it.
- Before a pull request, run `cargo fmt --all`, `cargo test --workspace`, and `pnpm lint` (desktop)
  or `pnpm typecheck` (extension) with `pnpm test`.
- The browser checks in `apps/extension/e2e` rewrite the browsers' helper registration on the
  machine they run on. CI runs them; run them locally only if you do not use Download Buddy there.
- DRM circumvention will not be accepted.
