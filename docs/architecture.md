# LibreCore architecture

## Goals

LibreCore is intended to become an independent browser engine and browser application. Its HTML, CSS, DOM, layout, rendering and JavaScript implementations are project-owned code. It must not use Chromium, Gecko or Android WebView as its web rendering engine.

The first platform is Android on ARM64. Platform-neutral engine crates should remain separate from Android application code so additional platforms can be considered later.

## Current implementation boundary

The workspace currently contains two small crates:

- librecore-dom: the parser-facing owned `Node` tree supports append, indexed insertion/removal, element attribute operations, read-only element metadata, mutable Text/Comment character data, subtree normalization and `text_content()`. A second, initial `DomTree` arena API now provides tree-scoped generational `NodeId` handles, parent/child relationships, append/insert/move/remove/replace, subtree destruction, descendant/connectivity checks, sibling navigation, stale-handle rejection, a linear-time invariant audit for slots/free lists, parent/child consistency and cycles; the arena-backed parser runs this audit before returning a parsed tree, element metadata access and element attribute read/set/remove operations. Element text content concatenates descendant text in tree order and excludes descendant comments; Text and Comment nodes return their own data; Document returns no text content. The arena-backed `DomTree` is the canonical parser output. The older owned `Node` representation remains only as a compatibility snapshot, without stable node identities or parent pointers. Both mutation APIs now enforce that a Document contains only comments and at most one document element, reject Text children and reject Document nodes beneath Elements; replacement operations validate before changing the tree. DocumentType nodes, doctype ordering, fragments, namespaces, and the complete DOM pre-insert validity algorithm remain unimplemented. Neither API is the complete DOM standard.
- librecore-html: one limited tokenizer and one experimental tree builder. `parse_to_dom_tree` is the canonical entry point and returns the arena-backed `DomTree`; legacy `parse` and `parse_tokens` APIs convert the validated arena tree into owned `Node` snapshots. This keeps all token handling and error recovery in a single implementation. The builder now creates an implied `html` document element and merges attributes from an explicit `html` start tag. It still covers only basic nesting, text, comments, void elements, a small amount of end-tag recovery, and limited paragraph, list-item and definition-list-item closure. Start-tag attribute parsing now handles leading equals signs as attribute-name data, solidus reconsumption and the self-closing marker only when `/>` is contiguous; unquoted attribute values continue to retain solidus characters. End-tag names terminate at a solidus before the rest of the malformed end-tag tail is discarded. The tokenizer decodes a small semicolon-terminated subset of named character references (amp, lt, gt, quot, apos and nbsp) and decimal/hexadecimal numeric references with optional semicolons, including the defined Windows-1252 C1 numeric-reference remappings. Comment tokenization handles abrupt empty-comment closures, the `--!>` end delimiter and unterminated comments. Malformed markup declarations and processing-instruction-like openers enter the bogus-comment state and consume through the next `>` or end of input. It also performs special-text scanning for script/style, title/textarea and plaintext. Script/style text is left literal; title/textarea text decodes the supported character references; plaintext consumes the remainder of the input as literal text. This does not include the full RCDATA/RAWTEXT/script-data state machines, escaped script states or the full appropriate-end-tag algorithm. Unknown and unterminated references are retained literally. The parser is not a conforming WHATWG HTML implementation.

The parser currently ignores doctypes in the DOM, ignores explicit self-closing syntax on ordinary HTML elements while correctly treating void elements as leaves, does not insert implied html/head/body elements, and does not implement insertion modes, the complete tokenizer state machines, the full named character-reference table, complete numeric-reference preprocessing, foster parenting, adoption-agency recovery or foreign content. Malformed input handling is intentionally limited and must not be treated as browser-grade error recovery.

These limitations are deliberate. Each feature must become testable before the next subsystem depends on it.

## Conformance-test integration

The HTML crate has an initial WPT-derived smoke subset in `crates/librecore-html/tests/wpt_smoke.rs`. Its inputs are selected from the pinned WPT tree-construction fixture at revision `8adb609c3585f9bc439c437d771f60ba8ed5cde7`. CI runs this subset separately and as part of the workspace tests. At present it checks tokenizer output for selected WPT fixture inputs and validates DOM arena invariants; it does not compare the full expected WPT document trees and is not a full WPT harness. The wider malformed-input corpus remains a project-owned regression suite.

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
