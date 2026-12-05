## What and why

<!-- What this changes for a player, a plugin author or a tool author, and why. -->

## How it was checked

<!-- There is no CI: say which of the checks of CONTRIBUTING.md you ran, and what you tried on a live game client. -->

- [ ] `pnpm format:check && pnpm lint && pnpm typecheck && pnpm test:ui`
- [ ] `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`
- [ ] `pnpm gen:types:check` and `cargo xtask plugin check`
- [ ] Tried on a live game client: <!-- what, or "does not touch the game" -->

## Security

<!-- Delete what does not apply. See docs/SECURITY_MODEL.md. -->

- [ ] Touches none of: the tool API, the commands of the window or their capability, injection, the macro sandbox.
- [ ] Touches one of them: <!-- which, and why it is still safe -->
