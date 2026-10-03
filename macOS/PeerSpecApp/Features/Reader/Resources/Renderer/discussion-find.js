/* Presentation-only discussion text and range highlighting. No source nodes are rewritten. */
(() => {
  const parser = new DOMParser();
  window.peerSpecDiscussionTexts = markup => markup.map(html => {
    const document = parser.parseFromString(DOMPurify.sanitize(html), 'text/html');
    return document.body.textContent;
  });

  window.peerSpecClearDiscussionFind = () => {
    if (window.CSS?.highlights) CSS.highlights.delete('discussion-find');
    window.getSelection()?.removeAllRanges();
  };

  window.peerSpecHighlightDiscussionFind = (start, length) => {
    const body = document.querySelector('.discussion-message-body');
    if (!body || start < 0 || length <= 0) return null;
    const walker = document.createTreeWalker(body, NodeFilter.SHOW_TEXT);
    const range = document.createRange();
    let offset = 0, beginning = false, complete = false;
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const end = offset + node.length;
      if (!beginning && start < end) {
        range.setStart(node, start - offset);
        beginning = true;
      }
      if (beginning && start + length <= end) {
        range.setEnd(node, start + length - offset);
        complete = true;
        break;
      }
      offset = end;
    }
    if (!complete) return null;
    window.peerSpecClearDiscussionFind();
    if (window.CSS?.highlights && window.Highlight) {
      if (!document.getElementById('discussion-find-style')) {
        const style = document.createElement('style');
        style.id = 'discussion-find-style';
        style.textContent = '::highlight(discussion-find) { background-color: #ffd65a; color: #151515; }';
        document.head.append(style);
      }
      CSS.highlights.set('discussion-find', new Highlight(range));
    } else {
      window.getSelection()?.addRange(range);
    }
    const rect = range.getBoundingClientRect();
    return { y: rect.top + window.scrollY, height: rect.height };
  };
})();
