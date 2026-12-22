# LibreCore

**LibreCore is an independent, free and open-source browser-engine project.**

Our goal is to build browser technology from the ground up, beginning with a small, testable HTML and DOM foundation and eventually growing into a browser engine and native Android browser.

> Built in Freedom. Engineered in the Open.

## Project decisions

| Area | Decision |
|---|---|
| Source licence | GNU General Public License v3.0 (GPL-3.0-only) |
| Scope | Engine and browser are open source |
| First platform | Android, initially ARM64 |
| Later platforms | Cross-platform architecture, introduced incrementally |
| Core implementation language | Rust |
| Android application language | Kotlin, with a native Rust integration layer |
| JavaScript | Develop an independent JavaScript engine (LibreJS) |

## Current status

**Early foundation / experimental — not a usable web browser.**

The repository contains a Rust workspace, a generational arena-backed DOM with parent/child relationships and consistency checks, a state-dispatched HTML tokenizer, and a single experimental arena-backed tree builder. The older owned-node parser APIs remain as compatibility snapshots. Unit tests and continuous-integration checks cover the implemented foundation. The tokenizer decodes the pinned 2,231-entry W3C named character-reference table alongside a numeric character-reference subset, and implements bounded special-text states for RCDATA, RAWTEXT, Script Data (including escape and double-escape substates), and Plaintext elements. Neither the tokenizer nor the tree builder is yet a complete WHATWG-conforming HTML implementation.

It does not yet implement standards-compliant HTML parsing, CSS, layout, painting, JavaScript execution, web networking, browser security isolation or an Android application. It cannot currently browse ordinary websites. Feature claims will be updated only after implementation and tests exist.

## Architecture direction

The long-term engine is divided into independently testable subsystems:

1. HTML tokenizer, parser and DOM.
2. CSS parsing, cascade and computed styles.
3. Layout and text shaping.
4. Painting, compositing and platform graphics.
5. LibreJS: an independent JavaScript parser, interpreter and virtual machine.
6. Networking, TLS integration, cookies and web storage.
7. Browser security boundaries and origin policy.
8. Platform integration, beginning with Android.

See docs/architecture.md and docs/roadmap.md.

## Development

Install a current stable Rust toolchain with Cargo, rustfmt and Clippy.

Run these checks from the repository root:

    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace

The workspace intentionally starts with no third-party Rust dependencies. Dependencies may be introduced when justified, after reviewing their maintenance, security and licence compatibility.

## Project principles

- Implement our own HTML, CSS, layout, rendering and JavaScript subsystems.
- Do not embed Chromium, Gecko, Android WebView or another browser engine as LibreCore's rendering engine.
- Use focused, documented platform libraries where appropriate (for example, TLS, fonts or image decoding), with a recorded dependency and licence review.
- Treat web content as untrusted input.
- Do not claim standards support or security guarantees without tests and evidence.
- Keep development public and make changes reviewable.

## Contributing and security

Read CONTRIBUTING.md before submitting changes. Security issues should be reported according to SECURITY.md.

## Licence

Original LibreCore source code is licensed under the GNU General Public License, version 3 only. See LICENSE.

Third-party dependencies, when added, retain their respective licences and must be reviewed for compatibility before adoption.
