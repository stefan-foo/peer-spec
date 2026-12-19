// Keep bookmarks to the original one-page tour working.
const tourPages = new Map([
  ["#guide", "git-review.html"],
  ["#android", "android.html"],
  ["#repo-files-title", "workbench.html#repo-files-title"],
  ["#web-design", "design.html#web-design"],
  ["#visual-reviews", "extensions.html#plugins"],
  ["#workbench", "workbench.html#workbench"],
  ["#example-undo", "workbench.html#example-undo"],
  ["#example-passage", "workbench.html#example-passage"],
  ["#downloads", "download.html"],
]);

function openBookmarkedPage() {
  const target = tourPages.get(window.location.hash);
  if (target) window.location.replace(target);
}

openBookmarkedPage();
window.addEventListener("hashchange", openBookmarkedPage);
