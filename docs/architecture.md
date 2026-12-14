# LibreCore architecture

## Goals

LibreCore is intended to become an independent browser engine and browser application. Its HTML, CSS, DOM, layout, rendering and JavaScript implementations are project-owned code. It must not use Chromium, Gecko or Android WebView as its web rendering engine.

The first platform is Android on ARM64. Platform-neutral engine crates should remain separate from Android application code so additional platforms can be considered later.

## Current implementation boundary

The workspace currently contains two small crates:

- librecore-dom: the parser-facing owned `Node` tree supports append, indexed insertion/removal, element attribute operations, read-only element metadata, mutable Text/Comment character data, subtree normalization and `text_content()`. A second, initial `DomTree` arena API now provides tree-scoped generational `NodeId` handles, parent/child relationships, append/insert/move/remove/replace, subtree destruction, descendant/connectivity checks, sibling navigation, stale-handle rejection, a linear-time invariant audit for slots/free lists, parent/child consistency and cycles; the arena-backed parser runs this audit before returning a parsed tree, element metadata access and element attribute read/set/remove operations. Element text content concatenates descendant text in tree order and excludes descendant comments; Text and Comment nodes return their own data; Document returns no text content. The arena-backed `DomTree` is the canonical parser output. The older owned `Node` representation remains only as a compatibility snapshot, without stable node identities or parent pointers. Both mutation APIs now enforce that a Document contains only comments and at most one document element, reject Text children and reject Document nodes beneath Elements; replacement operations validate before changing the tree. DocumentType nodes, doctype ordering, fragments, namespaces, and the complete DOM pre-insert validity algorithm remain unimplemented. Neither API is the complete DOM standard.
- librecore-html: a partial state-dispatched tokenizer and experimental tree builder. `parse_to_dom_tree` is the canonical entry point and returns the arena-backed `DomTree`; legacy `parse` and `parse_tokens` APIs convert the validated arena tree into owned `Node` snapshots. The tree builder currently has explicit `BeforeHead`, `InHead`, `AfterHead` and partial `InBody` insertion modes. It creates implied `html`, `head` and `body` elements, merges attributes from explicit html/head/body start tags, routes title/style/script content into the head, and retains comments before the root at Document level. In body it handles basic nesting, text, comments, void elements, ancestor end-tag recovery, paragraph auto-closure on block and repeated paragraph starts, and limited list-item and definition-list-item closure. The tokenizer has explicit top-level Data, RCDATA, RAWTEXT, Script Data and Plaintext dispatch states. RCDATA decodes the supported character-reference subset; RAWTEXT and Script Data preserve literal text in this stage; plaintext consumes the remainder of the input. The state implementation remains incomplete: script escaped/double-escaped states and the complete appropriate-end-tag logic are not implemented. Start-tag attribute parsing handles leading equals signs as attribute-name data, solidus reconsumption and the self-closing marker only when `/>` is contiguous; unquoted attribute values retain solidus characters. End-tag names terminate at a solidus before the malformed tail is discarded. Character references include a small semicolon-terminated named subset plus a small legacy semicolonless subset with attribute ambiguity handling, and decimal/hexadecimal numeric references with optional semicolons, including Windows-1252 C1 remappings. The full named-reference table and all character-reference states are absent. Comment tokenization handles abrupt empty-comment closures, the `--!>` delimiter, unterminated comments, and bogus-comment handling for malformed declarations and processing-instruction-like openers. This is not a conforming WHATWG HTML tokenizer or tree builder.

The parser currently ignores doctypes in the DOM, ignores explicit self-closing syntax on ordinary HTML elements while correctly treating void elements as leaves, and does not implement the complete insertion-mode set, doctype/quirks handling, table foster parenting, select/template/frameset modes, adoption-agency recovery, foreign content or full HTML namespace integration. DOM DocumentType and DocumentFragment nodes, complete pre-insert validity, full named references and complete numeric-reference preprocessing are also absent. Malformed-input regression cases currently assert termination and tree invariants; they do not yet verify all WHATWG parse-error codes and expected recovered trees.

These limitations are deliberate. Each feature must become testable before the next subsystem depends on it.

## Conformance-test integration

The HTML crate has an initial WPT-derived smoke subset in `crates/librecore-html/tests/wpt_smoke.rs`. Its inputs are selected from the pinned WPT tree-construction fixture at revision `8adb609c3585f9bc439c437d771f60ba8ed5cde7`. CI runs this subset separately and as part of the workspace tests. It checks tokenizer output and compares selected DOM structures for text-only input, repeated paragraphs and line-break elements; it is not a full WPT fixture parser or harness and does not execute the entire upstream corpus. The wider malformed-input corpus remains a project-owned regression suite that checks termination and DOM invariants rather than all expected trees and parse-error codes.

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
