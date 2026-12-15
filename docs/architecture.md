# LibreCore architecture

## Goals

LibreCore is intended to become an independent browser engine and browser application. Its HTML, CSS, DOM, layout, rendering and JavaScript implementations are project-owned code. It must not use Chromium, Gecko or Android WebView as its web rendering engine.

The first platform is Android on ARM64. Platform-neutral engine crates should remain separate from Android application code so additional platforms can be considered later.

## Current implementation boundary

The workspace currently contains two small crates:

- librecore-dom: the parser-facing owned `Node` tree supports append, indexed insertion/removal, element attribute operations, read-only element metadata, mutable Text/Comment character data, subtree normalization and `text_content()`. A second, initial `DomTree` arena API now provides tree-scoped generational `NodeId` handles, parent/child relationships, append/insert/move/remove/replace, subtree destruction, descendant/connectivity checks, sibling navigation, stale-handle rejection, a linear-time invariant audit for slots/free lists, parent/child consistency and cycles; the arena-backed parser runs this audit before returning a parsed tree, element metadata access, element attribute read/set/remove operations, and tree-order, case-sensitive `get_element_by_id` lookup. Element text content concatenates descendant text in tree order and excludes descendant comments; Text and Comment nodes return their own data; Document returns no text content. The arena-backed `DomTree` is the canonical parser output. The older owned `Node` representation remains only as a compatibility snapshot, without stable node identities or parent pointers. Both mutation APIs enforce that a Document contains only comments, at most one DocumentType and at most one document element, with the doctype before the element; direct Text children are rejected. DocumentFragment is implemented in both representations as a container whose children are spliced into the destination during insertion and replacement, leaving the fragment empty. The implementation validates the resulting Document child sequence before mutation. Namespaces, ProcessingInstruction/CDATA nodes, live ranges, mutation events, and the complete DOM pre-insert validity algorithm remain unimplemented. Neither API is the complete DOM standard.
- librecore-html: a partial state-dispatched tokenizer and experimental tree builder. `parse_to_dom_tree` is the canonical entry point and returns the arena-backed `DomTree`; legacy `parse` and `parse_tokens` APIs convert the validated arena tree into owned `Node` snapshots. The tree builder currently has explicit `BeforeHead`, `InHead`, `AfterHead`, partial `InBody`, `InTable`, `InTableBody`, `InRow`, `InCell`, `InCaption`, `InColumnGroup`, initial `InSelect` and `InSelectInTable` insertion modes. It creates implied `html`, `head` and `body` elements, merges attributes from explicit html/head/body start tags, routes title/style/script content into the head, and retains comments before the root at Document level. In body it handles basic nesting, text, comments, void elements, ancestor end-tag recovery, paragraph auto-closure on block and repeated paragraph starts, and limited list-item and definition-list-item closure. The table-mode slice builds implied table sections/rows, cells, captions and column groups; the initial select modes handle option/optgroup closure, nested-select recovery, input/textarea reprocessing, `hr` insertion, and reprocessing of table-structure tokens when a select is inside table scope; it handles basic nested tables, table-scoped row/cell/section end-tag recovery, an `InTableText` buffering mode that groups adjacent character tokens before deciding whether the whole run is whitespace or must be foster-parented, keeps hidden inputs in table context, foster-parents non-whitespace table text and other foster-parented elements. Fostered elements retain their own following text and descendants while open, and already-attached fostered nodes are not moved back under the table during stack cleanup. This intentionally limited stack model does not yet reproduce every WHATWG table insertion and foster-parenting case. Generic end-tag recovery is constrained by table scope, and an open foster-parented subtree retains subsequent text and descendants without being moved back under its table during stack cleanup. The tokenizer preprocesses CRLF and lone CR into LF and replaces null input characters with U+FFFD before tokenization. It has explicit top-level Data, RCDATA, RAWTEXT, Script Data and Plaintext dispatch states. RCDATA decodes the complete named-reference table and numeric-reference subset; RAWTEXT and Script Data preserve literal text; plaintext consumes the remainder of the input. Script data includes explicit Data, less-than, escape-start, escaped, escaped-less-than, double-escape-start, double-escaped, double-escaped-less-than and double-escape-end states, including dash/dash-dash transitions and a temporary buffer for case-insensitive `script` matching; appropriate end tags terminate Data and Escaped content, while double-escaped end markers only return to Escaped. Focused tests cover dash reconsumption, exact temporary-buffer matching, mixed-case markers and double-escape exit behavior. The full tokenizer remains incomplete: generic end-tag-open/name tokenization, parse-error reporting and other WHATWG tokenizer states are not fully implemented. Start-tag parsing now uses explicit tag-name, before/after-attribute-name, attribute-name, before-attribute-value, double-/single-quoted and unquoted attribute-value, after-quoted-value, and self-closing-start-tag states. It reconsumes malformed delimiters in the appropriate state, normalizes ASCII case, keeps the first duplicate attribute, decodes character references once when committing values, retains punctuation in unquoted values, and recognizes self-closing syntax only when the solidus is immediately followed by `>`. End-tag names terminate at a solidus before the malformed tail is discarded; generic end-tag attributes and the full WHATWG tag-open/error-reporting machinery are not represented by the current public token model. Character references use a generated 2,231-entry named-reference table from the pinned W3C HTML dataset revision `2ef7a579bcfd2693b98df35f20e51dff60e3fbef`, including multi-code-point values and legacy semicolonless aliases. Lookup uses longest-match selection and applies the attribute ambiguity rule before consuming legacy aliases. A regression test iterates over every table entry. Numeric references accept optional semicolons, use checked accumulation that replaces arbitrarily large overflow values with U+FFFD, and apply Windows-1252 C1 remappings. The complete tokenizer state graph, including all character-reference and script-data substates, remains unfinished. The named-reference table is complete for the pinned dataset; the complete character-reference state machine remains absent. Comment tokenization now uses explicit start, start-dash, comment, less-than, bang, end-dash, end and end-bang states, including abrupt closures and EOF recovery; malformed declarations and processing-instruction-like openers still use a bounded bogus-comment path. This is not a conforming WHATWG HTML tokenizer or tree builder.

The parser retains a DocumentType node before the document element and preserves quoted public/system identifiers from the supported basic `PUBLIC` and `SYSTEM` doctype forms. The tokenizer does not yet implement every malformed-doctype transition or the force-quirks flag, and the parser does not determine standards/limited-quirks/quirks mode. It ignores explicit self-closing syntax on ordinary HTML elements while correctly treating void elements as leaves, and does not implement the complete insertion-mode set or complete table foster-parenting algorithm, template/frameset modes, adoption-agency recovery, foreign content or full HTML namespace integration. DOM namespace support and the complete pre-insert validity algorithm are absent. Select handling is an initial subset, not full select/table-select conformance. Malformed-input regression cases now cover unmatched paragraph and break end tags, heading closure, nested list-item scope and ignored unrelated end tags in the head, but they do not yet verify all WHATWG parse-error codes and expected recovered trees.

These limitations are deliberate. Each feature must become testable before the next subsystem depends on it.

## Conformance-test integration

The HTML crate has an initial WPT-derived smoke suite in `crates/librecore-html/tests/wpt_smoke.rs`. Its inputs are selected from the pinned WPT tree-construction fixture at revision `8adb609c3585f9bc439c437d771f60ba8ed5cde7`. CI runs this suite separately and as part of workspace tests. It includes eleven focused smoke tests and a small reader for a vendored 44-case `#data` / `#document` subset in `crates/librecore-html/tests/fixtures/tree-construction-subset.dat`; expected DOM trees are serialized and compared with the fixture data. The selected cases cover text-only input, repeated paragraphs, line-break elements, doctype placement, script/title content in the head after an unrelated end tag, implicit table section/row/cell construction, paragraph reconstruction after a void block element, malformed html/head/body start/end tag recovery, RCDATA/script end-of-input behavior, implied table cells, table foster-parented character data, and select option-group construction, head-only elements encountered after the explicit head end tag, heading-level closure, repeated head title/link insertion, RAWTEXT and Script Data literal-markup behavior, and named-reference casing and attribute-ambiguity behavior. The upstream BSD-3-Clause fixture attribution and terms are retained in `crates/librecore-html/tests/fixtures/WPT-LICENSE.txt`. This is an initial expected-tree comparison harness, not a full WPT harness and does not execute the entire upstream corpus. The wider malformed-input corpus remains a project-owned regression suite that checks termination and DOM invariants rather than all expected trees and parse-error codes.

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
