# ADR-007 — An app canvas is a JSON Canvas file of HTML screens

Status: **Proposed (2026-10-24).** Follows D39, D41 and D42.

## Context

The user wants Claude Design-like boards: many screens of an application side by side, grouped by flow, in states and
at device sizes, with the flows between them, while single HTML designs keep working. Screens must stay ordinary HTML
files so agents and Open in browser work on them (standalone export, deferred in D59, would too). The board needs a file format that agents can
write and other tools can open.

## Decision

A canvas is a `.canvas` file in JSON Canvas 1.0 (jsoncanvas.org, MIT): group nodes are sections, file nodes are
screens (an HTML file; the node's size is the device size; `subpath` is the state the screen reads from its
fragment), edges are steps. One top-level and per-edge `peerspec` key adds what JSON Canvas lacks: the start screen
and the element a step starts from. Each screen renders in its own design frame; screens out of view show a cached
picture. The design system's components show as an interface-only Components section. There are no pages inside a
canvas; a specification may hold several canvases.

## Alternatives

- **A new Peer Spec format** (for example `.design.json` or a `.flow` file): nothing else could open it, and agents
  would learn a format of ours instead of a published one.
- **All screens inside one HTML file** (sections in one document): one huge file for agents to edit, no per-screen
  size, states or isolation, and every edit touches every screen.
- **Markdown with embedded frames**: mixes the specification's prose with layout and has no positions or edges.
- **Figma or Penpot files**: binary or tool-bound formats, not HTML, not editable by local agents.

## Consequences

- Obsidian and other JSON Canvas tools open the board (screens show as file links there); unknown fields are kept
  when Peer Spec writes it, but keys are re-sorted (Q11).
- File nodes use paths relative to the specification folder; Obsidian resolves file paths from the vault root, so
  its links resolve only when the vault is that folder.
- JSON Canvas draws nodes in array order (first at the bottom), so new sections are written first and screens after.
- Live frames are bounded (12) and the rest are pictures, so a large board stays usable.
- Steps start from CSS selectors, which can break when screens change; the canvas shows such steps from the node's
  side and says so.
