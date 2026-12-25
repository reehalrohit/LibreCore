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

The repository contains a zero-dependency Rust workspace with experimental foundations across Phases 1–5:

- `librecore-dom`: generational arena-backed DOM with parent/child relationships, invariant validation, and owned-node compatibility snapshots.
- `librecore-html`: state-dispatched HTML tokenizer (2,231-entry W3C named-reference table, numeric references, RCDATA/RAWTEXT/Script Data/Plaintext states) and experimental arena-backed tree builder.
- `librecore-css`: CSS Syntax Level 3 tokenizer, selector parser/matcher (type/universal/class/ID/attribute selectors and combinators), specificity calculator, stylesheet/inline parser, and cascade/inheritance resolver.
- `librecore-layout`: block/inline box tree construction, anonymous block wrapping, CSS box-model geometry, and line-wrapped text sizing via a pluggable `TextMeasurer`.
- `librecore-render`: painter-order display list generation and a pure-Rust RGBA software framebuffer with clipping, alpha blending, and scroll offsets.
- `librecore-js` (LibreJS): lexer, AST, recursive-descent parser, and bounded tree-walking interpreter with lexical scoping, closures, objects, arrays, `for` loops, native host functions, and step/call-depth limits.
- `librecore-net`: URL parser, same-origin security model, origin-isolated key/value storage, and scoped cookie jar (no network I/O or TLS library yet).
- `librecore-engine`: end-to-end `BrowserSession` integrating HTML parsing, inline `<script>` execution with an origin-scoped DOM/`localStorage` bridge, `<style>` extraction and cascade, layout, software rendering, navigation history, bookmarks, and origin permissions.
- `librecore-android` and `android/`: narrow, safe handle-based Rust session bridge and initial Kotlin `MainActivity` scaffold (JNI `cdylib` and ARM64 APK build pending Android SDK/NDK).

It does not yet implement standards-complete HTML/CSS/ECMAScript conformance, real font shaping, GPU rendering, live HTTP/TLS networking, process isolation, or a built ARM64 Android APK. It cannot currently browse ordinary websites. Feature claims are updated only after implementation and tests exist.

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
