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
- [x] Bounded special-text scanning for script/style and title/textarea with regression tests.
- [ ] HTML tokenizer conformance design and state-machine implementation.
- [x] Ignore self-closing flags on ordinary HTML elements while preserving void-element handling.
- [x] Limited paragraph auto-closure before selected block-level start tags.
- [x] Limited list-item auto-closure when a new `li` start tag appears.
- [x] Limited definition-list item auto-closure when a new `dt` or `dd` start tag appears.
- [x] Create an implied `html` document element and merge attributes from an explicit `html` start tag.
- [x] Enforce the initial Document child constraints in owned and arena mutation APIs (comments plus at most one element; no Text or nested Document nodes).
- [x] Add validated owned-node child replacement and regression coverage for Document replacement.
- [ ] Standards-oriented HTML tree-construction algorithm and insertion modes.
- [x] Basic owned-child mutation: append, indexed insertion and removal with bounds checks.
- [x] Arena-backed child replacement with safe same-parent and cross-parent moves.
- [x] Descendant checks, document connectivity checks and previous/next sibling traversal.
- [x] Element attribute lookup, insertion, update and removal in both the owned and arena-backed trees.
- [x] Read-only element metadata, Text/Comment character-data access and mutation, subtree text normalization, and basic `text_content()` access.
- [x] Initial arena-backed node identity and parent-child relationships with stale-handle protection.
- [x] Whole-tree invariant audit for slot/free-list consistency, parent-child reciprocity, duplicate references and cycles.
- [x] Validate arena-backed HTML parser output before returning it.
- [x] Build HTML directly into the arena-backed `DomTree` with parser regression coverage.
- [x] Compatibility adapter tests verify owned `Node` snapshots match the canonical arena tree across the supported HTML subset.
- [x] Use `DomTree` as the single HTML tree builder; retain owned `Node` parse APIs as compatibility snapshot adapters.
- [ ] Complete DOM hierarchy constraints and a standards-oriented mutation model.
- [ ] Comprehensive parser error-recovery tests.
- [x] Initial WPT-derived tokenizer smoke subset pinned to WPT revision `8adb609c3585f9bc439c437d771f60ba8ed5cde7` and run as a dedicated CI step.
- [ ] Full WPT harness, expected-DOM comparison and broad tokenizer/tree-construction corpus.

## Phase 2 — CSS and layout

- [ ] CSS tokenizer and parser.
- [ ] Selectors and specificity.
- [ ] Cascade and computed values.
- [ ] Block and inline formatting foundations.
- [ ] Basic text measurement and line layout.

## Phase 3 — Rendering

- [ ] Display list representation.
- [ ] Text, backgrounds, borders and images.
- [ ] Scrolling and clipping.
- [ ] Platform graphics backend.
- [ ] Screenshot-based regression tests.

## Phase 4 — LibreJS

- [ ] Lexer and parser.
- [ ] Syntax tree and interpreter.
- [ ] Value and object model.
- [ ] Garbage collection.
- [ ] Bytecode and virtual machine.
- [ ] ECMAScript conformance test strategy.

## Phase 5 — Browser platform

- [ ] HTTP and HTTPS request pipeline.
- [ ] TLS and certificate validation via reviewed libraries.
- [ ] URL parsing and origin model.
- [ ] Cookies, cache and storage.
- [ ] DOM APIs and browser event loop.
- [ ] Security isolation and permission model.

## Phase 6 — Android browser

- [ ] Kotlin Android application shell.
- [ ] Rust engine integration through a narrow native boundary.
- [ ] Navigation, tabs, history and bookmarks.
- [ ] Downloads and permissions.
- [ ] ARM64 packaging and device testing.

## Phase 7 — Compatibility and release readiness

- [ ] HTML, CSS and JavaScript conformance suites.
- [ ] Fuzzing and security review.
- [ ] Performance profiling on real devices.
- [ ] Accessibility and localization.
- [ ] Reproducible release builds and documented support policy.

A milestone is complete only when implementation, tests, documentation and review support that claim.
