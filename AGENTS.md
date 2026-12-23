# Instructions for AI assistants

**You write an application that uses `pravel-app`:** read [README.md](README.md). The framework itself has [a skill](https://github.com/praveldev/pravel/blob/main/skills/pravel/SKILL.md): read it too when you have not used pravel before.

**You change this repository:** read [CONTRIBUTING.md](CONTRIBUTING.md) first. In short:

- A change is done when these pass: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, the same with `--no-default-features`, `cargo test --workspace --no-default-features`, `cargo test --workspace --all-features`.
- No `unwrap`, `expect`, `panic!`, `todo!`, indexing or `unsafe` outside tests. The lints refuse them.
- Everything is in English, and every function has a `///` comment that says what it does and when it fails.
- No payload and no secret in an error, a log or `Debug` output.
- When you change what users write, change the README too: its Rust blocks run as tests.
