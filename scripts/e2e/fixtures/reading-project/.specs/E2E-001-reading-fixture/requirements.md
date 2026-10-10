# E2E-001 Reading fixture

A small specification that the end-to-end harness opens in the reader. It exercises headings,
lists, a table, links, inline code and a block quote, so a screenshot shows the common reader
styles in one view.

## Requirements

### REQ-001 Show the document

1. When the user selects this document, the reader shows its rendered Markdown.
2. The reader keeps the reading position when the user switches documents and back.

### REQ-002 Show common elements

| Element | Example |
|---|---|
| Inline code | `peer-spec-desktop` |
| Emphasis | *quiet* and **strong** |
| Link | [Design](design.md) |

> A block quote holds a note the reader should set apart from the body text.

- A bullet list item.
- A second item with a nested list:
  - nested one;
  - nested two.

## Out of scope

- Agents, discussions and edits. The harness reads only.
