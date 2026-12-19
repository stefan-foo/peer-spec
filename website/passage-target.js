// The reader targets a word over text and the enclosing passage in its whitespace.
window.PeerSpecPassageTargets = function (main) {
  const words = typeof Intl.Segmenter === "function" ? new Intl.Segmenter(undefined, { granularity: "word" }) : null;
  const box = document.createElement("div");
  box.className = "passage-target-box";
  box.setAttribute("aria-hidden", "true");
  document.body.append(box);
  let previous = null;

  function containsPoint(range, x, y) {
    return [...range.getClientRects()].some(r => x >= r.left - 1 && x <= r.right + 1 && y >= r.top - 1 && y <= r.bottom + 1);
  }

  function wordAt(block, x, y) {
    if (!block || !words || block.matches("pre")) return null;
    if (previous && block.contains(previous.startContainer) && containsPoint(previous, x, y)) return previous;
    const caret = document.caretPositionFromPoint?.(x, y) ?? document.caretRangeFromPoint?.(x, y);
    const node = caret?.offsetNode ?? caret?.startContainer;
    const offset = caret?.offset ?? caret?.startOffset;
    if (node?.nodeType !== Node.TEXT_NODE || !block.contains(node)) return null;
    for (const part of words.segment(node.data)) {
      if (part.index > offset) break;
      const end = part.index + part.segment.length;
      if (!part.isWordLike || offset > end) continue;
      const range = document.createRange();
      range.setStart(node, part.index);
      range.setEnd(node, end);
      if (containsPoint(range, x, y)) return range;
    }
    return null;
  }

  function paint(block, range) {
    previous = range;
    const rect = block && (range || block).getBoundingClientRect();
    main.toggleAttribute("data-passage-word", Boolean(range));
    if (!block) {
      box.classList.remove("visible");
      return;
    }
    const dx = range ? 2 : 6;
    const dy = range ? 1 : 4;
    box.dataset.kind = range ? "word" : "block";
    const appearing = !box.classList.contains("visible");
    if (appearing) box.style.transition = "none";
    box.style.width = (rect.width + 2 * dx) + "px";
    box.style.height = (rect.height + 2 * dy) + "px";
    box.style.transform = "translate(" + (rect.left - dx) + "px," + (rect.top - dy) + "px)";
    if (appearing) {
      box.getBoundingClientRect();
      box.style.removeProperty("transition");
    }
    box.classList.add("visible");
  }
  return { wordAt, paint };
};
