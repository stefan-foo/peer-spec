(() => {
  const main = document.querySelector("main");
  if (!main || typeof HTMLDialogElement === "undefined" || !HTMLDialogElement.prototype.showModal) return;
  let dialog, stage, image, closeButton, zoomButton, origin;

  function close() {
    dialog.close();
  }

  function scale(original) {
    stage.classList.toggle("original-pixels", original);
    zoomButton.setAttribute("aria-pressed", String(original));
    zoomButton.title = original ? "Fit screenshot to window" : "Show original pixels";
  }

  function toggleScale(point) {
    const bounds = image.getBoundingClientRect();
    const x = point ? (point.clientX - bounds.left) / bounds.width : .5;
    const y = point ? (point.clientY - bounds.top) / bounds.height : .5;
    const original = !stage.classList.contains("original-pixels");
    scale(original);
    if (original) {
      stage.scrollLeft = x * image.clientWidth - stage.clientWidth / 2;
      stage.scrollTop = y * image.clientHeight - stage.clientHeight / 2;
    }
  }

  function fit() {
    if (!dialog.open) return;
    const zoomable = image.complete && (image.naturalWidth > stage.clientWidth || image.naturalHeight > stage.clientHeight);
    zoomButton.hidden = !zoomable;
    stage.classList.toggle("can-zoom", zoomable);
    if (!zoomable) scale(false);
  }

  function createViewer() {
    dialog = document.createElement("dialog");
    dialog.id = "screenshot-viewer";
    dialog.setAttribute("aria-label", "Enlarged screenshot");
    dialog.innerHTML = '<div class="screenshot-actions"><button type="button" class="screenshot-zoom" aria-label="Original size" hidden><span aria-hidden="true"></span></button>' +
      '<button type="button" class="screenshot-close" aria-label="Close screenshot" title="Close screenshot"></button></div>' +
      '<div class="screenshot-stage" role="region" tabindex="0" aria-label="Screenshot"><img alt=""></div>';
    stage = dialog.querySelector(".screenshot-stage");
    image = stage.querySelector("img");
    closeButton = dialog.querySelector(".screenshot-close");
    zoomButton = dialog.querySelector(".screenshot-zoom");
    closeButton.addEventListener("click", close);
    zoomButton.addEventListener("click", () => toggleScale());
    dialog.addEventListener("click", event => {
      if (event.target === image) {
        if (!zoomButton.hidden) toggleScale(event);
      } else if (!event.target.closest("button")) {
        close();
      }
    });
    image.addEventListener("load", fit);
    dialog.addEventListener("close", () => {
      if (dialog.open || !origin) return;
      window.removeEventListener("resize", fit);
      origin.link.focus({ preventScroll: true });
      window.scrollTo({left: origin.x, top: origin.y, behavior: "instant"});
      origin = null;
    });
    document.body.append(dialog);
  }

  main.addEventListener("click", event => {
    if (event.defaultPrevented || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    const link = event.target.closest('a[href$=".webp"]');
    const description = link?.dataset.screenshotDescription ?? link?.querySelector("img")?.alt;
    if (description === undefined) return;
    event.preventDefault();
    if (!dialog) createViewer();
    origin = {link, x: window.scrollX, y: window.scrollY};
    scale(false);
    image.alt = description;
    image.src = link.href;
    dialog.showModal();
    closeButton.focus({ preventScroll: true });
    fit();
    window.addEventListener("resize", fit);
  });
})();
