(() => {
  const hero = document.querySelector("#feedback-title");
  const heading = document.querySelector("#select-heading");
  const back = document.querySelector("#back-to-prototype");
  function switchSurface(event, view, focus) {
    if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    hero.dataset.view = view;
    focus.focus({preventScroll: true});
  }
  heading.addEventListener("click", event => switchSurface(event, "request", back));
  heading.addEventListener("keydown", event => {
    if (event.key === " ") switchSurface(event, "request", back);
  });
  back.addEventListener("click", event => switchSurface(event, "prototype", heading));
  window.addEventListener("hashchange", () => { delete hero.dataset.view; });

  const preview = document.querySelector("#show-preview");
  const source = document.querySelector("#show-source");
  const panes = document.querySelector("#visual-comparison");
  const diff = document.querySelector("#source-comparison");
  function showDiff(show) {
    preview.setAttribute("aria-pressed", String(!show));
    source.setAttribute("aria-pressed", String(show));
    panes.inert = show;
    diff.hidden = !show;
  }
  preview.addEventListener("click", () => showDiff(false));
  source.addEventListener("click", () => showDiff(true));

  const proposals = [...document.querySelectorAll(".variation-proposals button")];
  const variationPreview = document.querySelector("#variation-preview");
  const capture = variationPreview.querySelector(".variation-capture");
  const appHeader = document.querySelector(".variation-app-header");
  const steps = document.querySelector(".variation-steps");
  const count = document.querySelector("#variation-count");
  const name = document.querySelector("#variation-name");
  const keep = document.querySelector("#keep-variation");
  const keepLabel = keep.querySelector("span");
  let index = 0;
  function showLayout(next) {
    index = (next + proposals.length) % proposals.length;
    const proposal = proposals[index];
    const id = proposal.dataset.layout;
    const title = proposal.querySelector("strong").textContent;
    count.textContent = (index + 1) + " / " + proposals.length;
    name.textContent = title;
    variationPreview.dataset.layout = id;
    capture.querySelector("img").src = "assets/layout-" + id + "-canvas.webp";
    capture.querySelector("img").alt = title + ". " + proposal.querySelector("span").textContent;
    for (const link of [capture, appHeader]) {
      link.href = "assets/layout-" + id + ".webp";
      link.setAttribute("aria-label", "Enlarge the PeerSpec workspace showing " + title);
    }
    proposals.forEach((button, i) => button.setAttribute("aria-pressed", String(i === index)));
    steps.hidden = false;
    keepLabel.textContent = "Keep this";
  }
  proposals.forEach((button, i) => button.addEventListener("click", () => {
    showLayout(i);
    const toolbar = steps.closest(".variation-toolbar");
    if (toolbar.getBoundingClientRect().bottom <= 0) {
      toolbar.scrollIntoView({block: "start"});
      document.querySelector("#next-variation").focus({preventScroll: true});
    }
  }));
  document.querySelector("#previous-variation").addEventListener("click", () => showLayout(index - 1));
  document.querySelector("#next-variation").addEventListener("click", () => showLayout(index + 1));
  steps.addEventListener("keydown", event => {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    showLayout(index + (event.key === "ArrowLeft" ? -1 : 1));
  });
  keep.addEventListener("click", () => {
    steps.hidden = !steps.hidden;
    name.textContent = (steps.hidden ? "Kept in this preview · " : "") + proposals[index].querySelector("strong").textContent;
    keepLabel.textContent = steps.hidden ? "Compare again" : "Keep this";
  });
})();
