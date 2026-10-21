# ADR-001 — Element places come from offsets written into the served copy

Status: **Proposed (2026-10-22).**

## Context

A mark must name the element's place in the source (byte range and lines) so the agent edits the right markup and
the discussion can relocate (D8, D10). The browser builds its own tree from the HTML: it inserts implied elements
(`tbody`, `head`), closes `p` and list items implicitly, moves misnested content, and scripts add or move nodes. The
browser does not expose source positions. The core has no HTML parser; `html5ever`'s tokenizer is in the lock only
through other crates and does not report byte offsets either (research §4).

## Decision

The design protocol serves a **transformed copy**: the core's tokenizer adds `data-ps-at="<offset>"` to every start
tag of the original bytes and inserts the probe script first in `<head>`. The browser's tree then carries, on every
parser-created element, the offset of the start tag it came from, whatever tree construction did. A click reports
that offset (or, for script-made elements, the nearest ancestor's, flagged). The core checks the offset against the
revision and derives the element's full range itself (`source_map`). The file on disk and every export use the
original bytes.

## Alternatives

- **Path matching**: the probe reports a child-index path and the core rebuilds the browser's tree to map it. Needs a
  full HTML5 tree builder that agrees with Chromium and WebKit on every malformed input; a new dependency or a large
  amount of code, and silent mismatches when it disagrees.
- **Text search**: send the element's outer HTML and find it in the source. The DOM serialisation differs from the
  source (attribute order, entities, whitespace, script changes) and repeated elements are ambiguous.
- **`html5ever` as a direct dependency**: still no byte offsets.

## Consequences

- Exact, engine-independent places for every element the file contains; a small tokenizer (no tree builder) to own
  and test, including raw-text and foreign-content states.
- Design scripts and CSS see one extra attribute per element (`[data-ps-at]`, `outerHTML`); a design that depends on
  exact attribute sets could behave differently in the app than in a browser. Accepted; documented in the reader
  feature doc.
- Elements created by scripts have no place of their own; marks fall back to the nearest source element (D22).
  Clones made from source elements (templates, `cloneNode`) copy the attribute, so an offset carried by more than one
  element is treated the same way rather than trusted. Implied `html`, `head`, `body` and `tbody` elements carry no
  attribute and are labelled as added by the browser. A design rendered entirely by script (React in the page)
  offers only its source elements as places.
- Untrusted projects run no scripts (D24), so the probe is absent there and no element can be marked.
