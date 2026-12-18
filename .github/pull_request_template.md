Closes #

## Summary

## Testing

- [ ] `cargo fmt --all --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace`
- [ ] `RUSTDOCFLAGS='-D warnings' cargo doc --no-deps --document-private-items`
- [ ] `cargo deny check` (when `Cargo.lock` or `deny.toml` changed)
- [ ] `LOBBY_BIN=target/release/lobby sh examples/demo.sh`
- [ ] `sh -n install.sh && sh -n examples/demo.sh`
- [ ] Tried on a real lobby (say which surface: page, worker, gate, brain)

If this changes behaviour compared with the Python original, say why and add it to
`docs/PARITY.md`.
