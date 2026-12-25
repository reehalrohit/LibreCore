# LibreCore roadmap

This roadmap describes intended milestones, not release-date commitments.

## Phase 0 — Repository and parser foundation

- [x] Public repository and GPL-3.0 licence.
- [x] Rust workspace.
- [x] Minimal DOM tree model.
- [x] Limited HTML tokenizer with unit tests.
- [x] CI checks for formatting, linting and tests.

## Phase 1 — HTML and DOM foundations

- [x] Experimental token-to-DOM tree builder with basic nesting and regression tests.
- [x] Limited, semicolon-terminated named and numeric character-reference decoding.
- [x] Parse and preserve quoted PUBLIC and SYSTEM identifiers on supported DOCTYPE tokens and DOM DocumentType nodes.
- [x] Add explicit doctype-name, PUBLIC/SYSTEM identifier, post-identifier and bogus-doctype recovery states, including a tested tokenizer `force_quirks` signal for malformed and unterminated declarations.
- [x] Recognize the DOCTYPE keyword independently of following whitespace, leaving missing-whitespace recovery to the doctype-name state, as covered by a WPT-derived regression case.
- [x] Bounded special-text scanning for script/style and title/textarea with regression tests.
- [x] Script-data escaped/double-escaped dash and dash-dash substates with end-marker regression tests; complete tokenizer conformance remains pending.
- [x] Expand script-data handling with explicit escape-start, escaped-less-than, double-escape-start/end and temporary-buffer states; full WHATWG tokenizer conformance remains pending.
- [x] Introduce explicit top-level Data, RCDATA, RAWTEXT, Script Data and Plaintext dispatch states with focused regression tests.
- [x] Expand curated semicolon-terminated named character references and test attribute ambiguity for legacy semicolonless names.
- [x] Decode a small, tested subset of standard multi-code-point named references in text and attribute values.
- [x] Consume arbitrarily long decimal and hexadecimal numeric references safely, replacing values that overflow the Unicode code-point accumulator with U+FFFD.
- [x] Normalize CRLF and lone CR to LF and replace null input characters before tokenization.
- [x] Integrate the complete 2,231-entry named-reference table from the pinned W3C HTML dataset, including multi-code-point values and legacy semicolonless aliases, with longest-match and attribute ambiguity handling.
- [x] Replace delimiter scanning with explicit comment start, less-than, bang, end, abrupt-close and EOF-recovery states, covered by regression tests.
- [x] Match WHATWG comment EOF recovery by emitting comment data without flushing pending delimiter dashes from start-dash, end-dash, end or end-bang states.
- [x] Correct comment less-than/bang/dash reconsumption so nested-comment recovery processes each character in the exact subsequent WHATWG state.
- [x] Replace start-tag delimiter scanning with explicit tag-name and attribute states, including quoted/unquoted values, duplicate-attribute handling, delimiter reconsumption and self-closing syntax.
- [x] Parse end-tag names and ignored attribute tails with explicit quoted/unquoted states so embedded `>` characters do not truncate end tags.
- [x] Discard incomplete start- and end-tag tokens at EOF, with regression coverage for unfinished tag names and quoted/unquoted attribute tails.
- [x] Preserve partial PUBLIC and SYSTEM identifier values when EOF occurs inside an unterminated quoted DOCTYPE identifier, while setting force-quirks.
- [ ] Complete the WHATWG HTML tokenizer state machine, including all script escaped/double-escaped, tag/comment/doctype and character-reference substates.
- [x] Ignore self-closing flags on ordinary HTML elements while preserving void-element handling.
- [x] Limited paragraph auto-closure before selected block-level start tags.
- [x] Limited list-item auto-closure when a new `li` start tag appears.
- [x] Limited definition-list item auto-closure when a new `dt` or `dd` start tag appears.
- [x] Create an implied `html` document element and merge attributes from an explicit `html` start tag.
- [x] Enforce the initial Document child constraints in owned and arena mutation APIs (comments plus at most one element; no Text or nested Document nodes).
- [x] Add validated owned-node child replacement and regression coverage for Document replacement.
- [x] Add DocumentFragment containers to owned and arena DOM trees, with splice-on-insert/replace semantics and validation before Document mutation.
- [x] Add an initial insertion-mode state machine for BeforeHead, InHead, AfterHead and partial InBody, including implied head/body elements.
- [x] Add an initial table insertion-mode slice for table sections, rows, cells, captions and column groups, with basic nested-table mode restoration.
- [x] Add bounded foster parenting for non-whitespace table text and fostered elements, with malformed table recovery tests.
- [x] Add `InTableText` buffering so adjacent character tokens are classified as one whitespace or non-whitespace run before insertion.
- [x] Keep hidden inputs in table context instead of foster-parenting them as ordinary table start tags.
- [x] Preserve foster-parented element descendants and end-of-input placement; prevent row, cell and section end tags from crossing table scope boundaries.
- [x] Add initial select and select-in-table insertion modes for option/optgroup closure, nested-select recovery, input/textarea reprocessing, `hr` insertion and table-token reprocessing, with parser regression tests.
- [x] Add a `ParsedDocument` API with the complete WHATWG legacy quirks public/system identifier list, HTML 4.01 versus XHTML 1.0 limited-quirks handling, ASCII case-insensitive matching, missing/forced-quirks and non-HTML-name rules; full initial/before-html insertion-mode tree construction remains pending.
- [ ] Complete standards-oriented HTML tree construction, including the full initial/doctype mode algorithm, table/select/template/frameset, foreign content, foster parenting and adoption-agency recovery.
- [x] Basic owned-child mutation: append, indexed insertion and removal with bounds checks.
- [x] Arena-backed child replacement with safe same-parent and cross-parent moves.
- [x] Descendant checks, document connectivity checks and previous/next sibling traversal.
- [x] Element attribute lookup, insertion, update and removal in both the owned and arena-backed trees.
- [x] Tree-order, case-sensitive `get_element_by_id` lookup in owned and arena-backed DOM trees.
- [x] Read-only element metadata, Text/Comment character-data access and mutation, subtree text normalization, and basic `text_content()` access.
- [x] Initial arena-backed node identity and parent-child relationships with stale-handle protection.
- [x] Whole-tree invariant audit for slot/free-list consistency, parent-child reciprocity, duplicate references and cycles.
- [x] Validate arena-backed HTML parser output before returning it.
- [x] Build HTML directly into the arena-backed `DomTree` with parser regression coverage.
- [x] Compatibility adapter tests verify owned `Node` snapshots match the canonical arena tree across the supported HTML subset.
- [x] Use `DomTree` as the single HTML tree builder; retain owned `Node` parse APIs as compatibility snapshot adapters.
- [ ] Complete DOM hierarchy constraints and a standards-oriented mutation model.
- [x] Add a project-owned malformed-input regression corpus that checks parser termination and DOM invariants.
- [x] Add focused recovery for unmatched paragraph and break end tags, heading closure, nested list-item scope, and unrelated end tags in the head.
- [ ] Comprehensive parser error-recovery tests with expected tree and parse-error outcomes across the WHATWG cases.
- [x] Initial WPT-derived tokenizer/tree-construction smoke subset pinned to WPT revision `8adb609c3585f9bc439c437d771f60ba8ed5cde7`, with 12 focused smoke tests and 1 fixture-runner test over 43 unique vendored #data/#document expected-tree fixtures drawn from `tests1.dat` and `tests2.dat`, run in a dedicated CI step.
- [ ] Full WPT harness, expected-DOM comparison and broad tokenizer/tree-construction corpus.

## Phase 2 — CSS and layout

- [x] Initial CSS Syntax Level 3 tokenizer and stylesheet/inline parser (`librecore-css`).
- [x] Initial selectors (type, universal, class, ID, attribute, combinators) and specificity calculation.
- [x] Initial cascade, `!important`, inline styles, inheritance, and computed values.
- [x] Initial block and inline box tree with anonymous block wrapping and box-model geometry (`librecore-layout`).
- [x] Basic pluggable text measurement trait and word-wrapping line layout.
- [ ] Full CSS/layout conformance (flexbox, grid, inline shaping, floats, positioning, shorthands).

## Phase 3 — Rendering

- [x] Initial display list representation (`librecore-render`).
- [x] Software framebuffer painting for solid backgrounds, borders, and placeholder text glyphs.
- [x] Clipping and scroll offsets.
- [x] Deterministic RGBA pixel assertions in unit tests.
- [ ] Real font shaping/rasterization, images, and platform GPU graphics backend.

## Phase 4 — LibreJS

- [x] Initial lexer and recursive-descent parser (`librecore-js`).
- [x] AST and bounded tree-walking interpreter (lexical scoping, closures, objects, arrays, `for` loops, native host functions, step/depth budgets).
- [ ] Full value/object model, prototypes, and standard built-ins.
- [ ] Garbage collection.
- [ ] Bytecode compiler and virtual machine.
- [ ] ECMAScript conformance test strategy.

## Phase 5 — Browser platform

- [x] Initial URL parser and origin model (`librecore-net`).
- [x] Initial origin-isolated storage and host/path/Secure/HttpOnly cookie jar.
- [x] Initial HTTP request/response descriptor types.
- [x] Initial end-to-end `BrowserSession` (`librecore-engine`) connecting HTML, CSS, layout, rendering, LibreJS DOM/`localStorage` bridge, history, bookmarks, and origin permissions.
- [ ] Live HTTP/HTTPS request pipeline.
- [ ] TLS and certificate validation via reviewed libraries.
- [ ] Full DOM APIs and browser event loop.
- [ ] Full security isolation and permission model.

## Phase 6 — Android browser

- [x] Initial Kotlin Android application shell scaffold (`android/app/src/main/kotlin/org/librecore/browser/MainActivity.kt`).
- [x] Safe Rust handle-based session bridge (`librecore-android`).
- [x] In-engine navigation history, tabs (via handles), and bookmarks.
- [ ] JNI `cdylib` shim, downloads UI, and permission prompts.
- [ ] ARM64 packaging and device testing.

## Phase 7 — Compatibility and release readiness

- [ ] HTML, CSS and JavaScript conformance suites.
- [ ] Fuzzing and security review.
- [ ] Performance profiling on real devices.
- [ ] Accessibility and localization.
- [ ] Reproducible release builds and documented support policy.

A milestone is complete only when implementation, tests, documentation and review support that claim.
