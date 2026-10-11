# Reader performance with large documents

| Field | Content |
|---|---|
| Proof | Reader performance (desktop/DESIGN.md item 58) |
| Date | 2026-10-06 |
| Build commit | 91bf100 (baseline) and the commit that adds this report; tree with the renderer changes only |
| Target | Windows 11 Pro 10.0.26200, x64 |
| Versions | Chrome 154.0.8037.98 headless (`--headless=new`), Node 24.14.1; Mermaid 11.17.2, DOMPurify 3.4.15 (vendored) |
| Observer | Manual, with the harness in `reader-performance/` |

## Steps

1. `reader-performance/generate.mjs` builds renderer markup shaped like the core's (`crates/peer-spec-core/src/reader.rs`: a `data-ps-source` span per text run, offset and slug heading anchors, `pre[data-ps-source] > code.language-*`). **large**: 2.0 MB of Markdown text, 3.4 MB of markup, 30,621 spans, 801 headings, 134 tables of 30 rows, 200 code blocks (40 Swift, highlighted), 50 Mermaid flowcharts (20 render, the rest are limit notices). **medium**: a quarter of that with 12 diagrams.
2. `reader-performance/server.mjs` serves `renderer/hosts/tauri.html` (with `hosts/tauri.js`, the shim the app uses) into a `sandbox="allow-scripts"` frame of `harness.html`, which plays the content surface: it sizes the frame to each `documentHeight`, owns scrolling, sends `setReaderViewport` and times host calls.
3. `node reader-performance/drive.mjs <renderer> vendor/renderer/vendor <large|medium> <runs>` runs the installed Chrome headless over the DevTools protocol. Each run: render (`savedPosition` 0), `setDiscussionCreationEnabled(true)` (the app enables it for every shown document), scroll to the middle, render again with one word changed (`preservePosition`, the live refresh), find "renderer" (first, next), reveal a heading at about 40 % of the document. The baseline is a copy of `renderer/` at 91bf100.
4. `MARKS=1` adds timing marks between the stages of `peerSpecRender`; `CV=1` adds `content-visibility: auto` to every top-level block (an experiment, not adopted).

Not measured: CEF itself, the core's IPC check of each frame envelope, the core's Markdown rendering, painting and scrolling smoothness on screen, and WebKit.

## Results

Milliseconds, median of 3 runs (baseline large: 1 run).

| Step | large before | large after | medium before | medium after |
|---|---|---|---|---|
| Open (render call, incl. first layout) | 4,163 | 4,325 (3,728 with Mermaid already loaded) | 2,259 | 2,269 |
| Start controls on (`setDiscussionCreationEnabled`) | 134,417 | 791 | 9,958 | 226 |
| Refresh after a change on disk | 5,033 | 2,056 | 2,194 | 659 |
| Find, first match | 407 | 245 | 144 | 66 |
| Reveal a heading | 198 | 189 | 57 | 53 |
| `documentHeight` reports while opening | 2 | 2 | 2 | 2 |

Stages of opening large (after, Mermaid loaded): sanitize 600, reading-position keys 75-130, links and Swift highlighting 100, Mermaid 1,760-1,880 (20 diagrams, about 90 ms each; loading Mermaid adds about 450 once per frame), first layout of the 587,000 px document 740-925. Refresh: sanitize 420-500, diagrams 8-12 (copied), layout 640.

Before the change, positioning the start controls re-ran on every layout change of the document (window resize, image load, diagram resize), so with large it took minutes each time.

Rejected, measured:

| Experiment | Result |
|---|---|
| `content-visibility: auto; contain-intrinsic-size: auto 120px` on top-level blocks | first layout 740 → 112, but start controls 791 → 7,501, first find 245 → 22,582 (each range rectangle lays out its skipped block), and the document height was estimated (439,053 instead of 586,963) and changed while scrolling |
| DOMPurify `RETURN_DOM_FRAGMENT` instead of a string and `innerHTML` | 0 to 100 faster, within run-to-run noise; not worth changing the sanitizer path |

## Decision

The quadratic and per-diagram layout costs are removed and diagrams are copied on refresh (item 58). Opening a new document still waits for Mermaid (at most 20 diagrams) and one full layout; deferring diagrams or blocks would move content under the reader or the host-owned scroll position, so it was not done.
