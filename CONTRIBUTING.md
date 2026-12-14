# Contributing to LibreCore

Thank you for considering a contribution.

## Before starting

- Read the project README, architecture and roadmap.
- Check existing issues and pull requests before starting substantial work.
- For large changes, open an issue describing the proposal first.
- Do not introduce an existing browser engine as a replacement for LibreCore's own rendering implementation.

## Development requirements

Install stable Rust with Cargo, rustfmt and Clippy. From the repository root, run:

    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace

Keep changes focused. Add tests for new behavior and regression tests for bug fixes. Update documentation when behavior or project boundaries change.

## Code expectations

- Prefer safe Rust; unsafe code is forbidden by the workspace lint unless a future, separately reviewed change explicitly revises that policy.
- Avoid unnecessary dependencies.
- Document incomplete or non-standard behavior.
- Do not silently claim standards conformance.
- Treat malformed documents and untrusted input as normal test cases.
- Explain important design trade-offs in pull requests.

## Pull requests

A pull request should include:
1. What changed and why.
2. Tests added or updated.
3. Commands executed and their results.
4. Known limitations or follow-up work.

By submitting a contribution, you agree that your contribution is made available under the repository's GPL-3.0-only licensing terms. Do not submit code you do not have the right to contribute.

Contributors are encouraged to use the Developer Certificate of Origin sign-off process (git commit -s). See https://developercertificate.org/.
