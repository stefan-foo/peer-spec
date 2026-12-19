const menuButton = document.querySelector(".menu-toggle");
const siteMenu = document.getElementById("site-menu");
const mast = siteMenu.parentElement;
const pageControls = mast.querySelector(".page-controls");
const homeLink = pageControls.querySelector(".phone-home");
const discussionButton = pageControls.querySelector(".discussion-launcher");
const compactWidth = window.matchMedia("(max-width: 72rem)");
const phoneWidth = window.matchMedia("(max-width: 44.99rem), (pointer: coarse) and (orientation: landscape) and (max-width: 60rem) and (max-height: 30rem)");
const menuHome = document.createElement("a");
menuHome.href = homeLink.href;
menuHome.textContent = "Home";

homeLink.addEventListener("click", event => {
  if (!homeLink.hasAttribute("aria-current") || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
  event.preventDefault();
  window.PeerSpecPassages?.close();
  displayMenu(false);
  homeLink.focus({preventScroll: true});
  window.scrollTo(0, 0);
});

function placePageControls() {
  if (compactWidth.matches) siteMenu.before(pageControls);
  else siteMenu.after(pageControls);
}

function displayMenu(open) {
  menuButton.setAttribute("aria-expanded", String(open));
}

function menuIsOpen() {
  return menuButton.getAttribute("aria-expanded") === "true";
}

function fitMenu() {
  const compact = compactWidth.matches;
  const menuHadFocus = siteMenu.contains(document.activeElement);
  const controlHadFocus = pageControls.contains(document.activeElement) && document.activeElement;
  if (compact && !homeLink.hasAttribute("aria-current")) siteMenu.querySelector(".nav-features").prepend(menuHome);
  else menuHome.remove();
  if (pageControls.parentElement === mast) placePageControls();
  displayMenu(false);
  if (compact && menuHadFocus) menuButton.focus();
  if (controlHadFocus) {
    const target = !compact && controlHadFocus === menuButton ? siteMenu.querySelector("a") : controlHadFocus;
    target.focus({preventScroll: true});
  }
}

menuButton.addEventListener("click", () => {
  window.PeerSpecPassages?.close();
  const open = !menuIsOpen();
  displayMenu(open);
  if (open) siteMenu.querySelector("a").focus({preventScroll: true});
});
document.addEventListener("keydown", event => {
  if (event.key === "Escape" && compactWidth.matches && menuIsOpen()) {
    event.preventDefault();
    displayMenu(false);
    menuButton.focus({preventScroll: true});
  }
});
document.addEventListener("pointerdown", event => {
  if (compactWidth.matches && menuIsOpen() && !menuButton.contains(event.target) && !siteMenu.contains(event.target)) {
    displayMenu(false);
  }
});
siteMenu.addEventListener("click", event => {
  if (compactWidth.matches && event.target.closest("a")) displayMenu(false);
});
compactWidth.addEventListener("change", fitMenu);
fitMenu();

// The same controls stay reachable inside the phone's native modal focus boundary.
window.PeerSpecNavigation = {
  phoneWidth,
  setDiscussion(openDialog) {
    if (compactWidth.matches) displayMenu(false);
    discussionButton.setAttribute("aria-expanded", String(Boolean(openDialog)));
    const parent = openDialog && phoneWidth.matches ? openDialog : mast;
    if (pageControls.parentElement === parent) return;
    if (parent === mast) placePageControls();
    else parent.append(pageControls);
  },
};
