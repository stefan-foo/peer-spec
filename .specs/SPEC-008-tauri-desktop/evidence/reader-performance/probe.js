(function () {
  const longtasks = [];
  let marks = [];
  let last = 0;
  window.__t = label => {
    const now = performance.now();
    if (label === "start") marks = [];
    else marks.push(`${label}=${Math.round(now - last)}`);
    last = now;
  };
  try {
    new PerformanceObserver(list => list.getEntries().forEach(e => longtasks.push(Math.round(e.duration)))).observe({ type: "longtask", buffered: true });
  } catch (error) { longtasks.push(-1); }
  window.addEventListener("message", event => {
    if (event.source !== window.parent || !event.data || event.data.probe === undefined) return;
    event.stopImmediatePropagation();
    if (event.data.probe === "marks") {
      window.parent.postMessage({ probeResult: marks.join(" ") }, "*");
      return;
    }
    const result = event.data.probe === "longtasks"
      ? { count: longtasks.length, total: longtasks.reduce((a, b) => a + b, 0), max: Math.max(0, ...longtasks), over200: longtasks.filter(d => d > 200).length }
      : null;
    longtasks.length = 0;
    window.parent.postMessage({ probeResult: result }, "*");
  }, true);
})();
