# LibreCore architecture

## Goals

LibreCore is intended to become an independent browser engine and browser application. Its HTML, CSS, DOM, layout, rendering and JavaScript implementations are project-owned code. It must not use Chromium, Gecko or Android WebView as its web rendering engine.

The first platform is Android on ARM64. Platform-neutral engine crates should remain separate from Android application code so additional platforms can be considered later.

## Current implementation boundary

The workspace currently contains nine zero-dependency crates (all under `unsafe_code = "forbid"`, MSRV 1.74):

- `librecore-dom`: generational arena-backed `DomTree` with tree-scoped `NodeId` handles, parent/child relationships, `Document`/`DocumentType`/`DocumentFragment` invariants, linear-time `validate_invariants()` and `normalize()`, first-match `get_element_by_id`, plus the owned `Node` compatibility snapshot with iterative `Drop`, `normalize()`, and `text_content()`.
- `librecore-html`: state-dispatched tokenizer (2,231-entry W3C named-reference table from revision `2ef7a579bcfd2693b98df35f20e51dff60e3fbef` with zero-alloc stack lookup, checked numeric references with Windows-1252 C1 remapping, unified `parse_tag` with $O(k)$ duplicate-attribute tracking, RCDATA/RAWTEXT/Script Data/Plaintext states including `EscapeStartDash` → `EscapedDashDash` recovery, comment/doctype states with `force_quirks`) and arena-backed tree builder (`BeforeHead`, `InHead`, `AfterHead`, partial `InBody`, `InTable`, `InTableText`, `InTableBody`, `InRow`, `InCell`, `InCaption`, `InColumnGroup`, initial `InSelect`/`InSelectInTable`, initial `InTemplate`/`InFrameset`) with table/button scoping and `DocumentMode` classification. Two existing tokenizer behaviors remain deliberately preserved pending full WPT transition: global `\0` → `U+FFFD` preprocessing and discarding incomplete matching special end tags at EOF. Adoption-agency and foreign-content modes remain unimplemented.
- `librecore-css`: CSS Syntax Level 3 tokenizer, selector parser/matcher (type, universal, class, ID, attribute matchers, descendant/child/sibling combinators), specificity calculator, stylesheet/inline parser with top-level `;` recovery, and cascade/inheritance engine (`!important`, inline styles, `border` shorthand, `rgb`/`rgba`/hex/named colors, `px`/`em`/`rem`/`%`).
- `librecore-layout`: block/inline box tree construction (capped at `MAX_LAYOUT_DEPTH = 128` with iterative text flattening), `display: none` pruning, anonymous block wrapping, CSS box-model geometry, `text-align` line positioning, per-inline-run `TextRun` styling, and word-wrapped text sizing via a pluggable `TextMeasurer`.
- `librecore-render`: painter-order `DisplayList` generation (emitting per-run inline colors and font sizes) and pure-Rust RGBA8888 `Framebuffer` with alpha blending, borders, clipping, scroll offsets, and placeholder monospace glyph boxes. Real font shaping and GPU backends remain future work.
- `librecore-js` (LibreJS): lexer, AST, depth-bounded recursive-descent parser, and tree-walking interpreter supporting lexical scoping, closures, objects, arrays, `for`/`while` loops with `break`/`continue` (running `for` update on `continue`), `typeof`, native host functions, basic string/array methods, and `max_steps`/`max_call_depth`/array-index limits.
- `librecore-net`: URL parser (rejecting userinfo and port 0, normalizing paths, resolving relative/protocol-relative references), same-origin/secure-context `Origin` model, origin-isolated `OriginStorage`, RFC 6265 §5.1.4 path-matched `CookieJar` (`Secure`/`HttpOnly`), and `Request`/`Response` descriptors. No live network I/O or TLS dependency is included yet.
- `librecore-engine`: end-to-end `BrowserSession` integrating HTML parsing, inline `<script>` execution (origin-scoped `console.log`, `document.getElementById` element handle, and `localStorage`), `<style>` extraction and cascade, layout, software rendering, navigation history, bookmarks, and origin permissions.
- `librecore-android` (paired with the Kotlin scaffold in `android/`): narrow, safe handle-based `NativeBridge` managing multi-tab `BrowserSession` instances. The JNI `cdylib` and ARM64 APK build await Android SDK/NDK setup.

These limitations are deliberate. Each feature must become testable before the next subsystem depends on it.

## Conformance-test integration

The HTML crate has an initial WPT-derived smoke suite in `crates/librecore-html/tests/wpt_smoke.rs`. Its inputs are selected from the pinned WPT tree-construction fixture at revision `8adb609c3585f9bc439c437d771f60ba8ed5cde7`. CI runs this suite separately and as part of workspace tests. It contains 13 tests total (12 focused smoke tests and 1 fixture-runner test) over a vendored 43-case unique `#data` / `#document` subset in `crates/librecore-html/tests/fixtures/tree-construction-subset.dat`; expected DOM trees are serialized (with sorted attributes and DOCTYPE identifiers) and compared with the fixture data. The selected cases cover text-only input, repeated paragraphs, line-break elements, doctype placement, script/title content in the head after an unrelated end tag, implicit table section/row/cell construction, paragraph reconstruction after a void block element, malformed html/head/body start/end tag recovery, RCDATA/script end-of-input behavior, implied table cells, table foster-parented character data, and select option-group construction, head-only elements encountered after the explicit head end tag, heading-level closure, repeated head title/link insertion, RAWTEXT and Script Data literal-markup behavior, and named-reference casing and attribute-ambiguity behavior. The upstream BSD-3-Clause fixture attribution and terms are retained in `crates/librecore-html/tests/fixtures/WPT-LICENSE.txt`. This is an initial expected-tree comparison harness, not a full WPT harness and does not execute the entire upstream corpus. The wider malformed-input corpus remains a project-owned regression suite that checks termination and DOM invariants rather than all expected trees and parse-error codes.

## Intended subsystem boundaries

### HTML and DOM

The HTML subsystem will eventually provide standards-oriented tokenization, tree construction, parser error recovery and integration with the DOM model. The DOM subsystem will grow toward standard node relationships, mutation, namespaces and event behavior. The current tree builder is a stepping stone, not the final parser architecture.

### CSS and style

Separate crates are planned for CSS tokenization/parsing, selector matching, cascade and computed styles. CSS layout-affecting properties will feed the layout subsystem.

### Layout and rendering

Layout will compute geometry independently of the platform renderer. Rendering will translate display items into graphics operations. Platform-specific graphics integration must not leak into HTML or CSS parsing.

### JavaScript (LibreJS)

LibreJS is planned as an independent JavaScript implementation: lexer, parser, syntax tree, interpreter, bytecode/VM, memory management and standard built-ins. Browser APIs and DOM bindings will be layered on only after the language runtime has a tested foundation.

### Networking and storage

Networking will provide request/response abstractions and integrate carefully reviewed TLS and certificate-validation libraries. Storage will isolate cookies, cache and origin-scoped web storage. Security and origin checks must be designed before exposing these systems to page scripts.

### Platform integration

The Android application will use Kotlin for Android-facing UI and lifecycle integration, with a narrow native interface to Rust engine components. The engine must remain usable without Android-specific dependencies.

## Dependency and licence policy

The workspace starts without third-party Rust dependencies. Dependencies may be added for well-defined support functions such as TLS, image decoding, font handling or platform integration only after maintenance, security and licence review. Every dependency must be recorded for release notices and GPL compatibility review.

## Security posture

All web content is untrusted. Parsers must be defensive, avoid panics on malformed input, and receive fuzzing and regression tests as they mature. Network, storage and script execution must be constrained by explicit origin and permission boundaries. This early project is not yet safe or suitable for general-purpose browsing.

## Engineering rules

- Keep crates focused and independently testable.
- Document incomplete or non-standard behavior.
- Add regression tests for every parser or runtime bug.
- Run formatting, linting and unit tests in CI.
- Review dependencies before adoption.
- Do not claim standards conformance without test evidence.
