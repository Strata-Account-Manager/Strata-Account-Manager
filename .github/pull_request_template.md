<!--
  Pull Request Template for Strata Account Manager (SAM)
  @version 1.0.0
  Changelog:
  - 1.0.0 (2026-12-14): Initial PR checklist enforcing modular Rust/Svelte standards and zero-leak hygiene.
-->

## Summary
- Describe what this pull request changes and why.
- Link related issue(s): Closes #

## Verification Checklist
- [ ] All code, comments, logs, errors, and UI strings are in clear English.
- [ ] Zero `.unwrap()` / `.expect()` introduced in production Rust paths (`crates/*/src/**`, `src-tauri/src/**`).
- [ ] Zero secrets, raw cookies, or unredacted credentials logged or committed.
- [ ] `cargo test --workspace` passes.
- [ ] `cargo test -p sam-core --test governance_audit_test` passes.
- [ ] `pnpm --dir ui check && pnpm --dir ui build` passes.
- [ ] Any new dependencies are GPLv3-compatible and documented in `THIRD-PARTY.md`.
