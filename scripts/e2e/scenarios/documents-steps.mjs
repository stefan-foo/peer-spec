// Steps on the document bar's Documents pop-up: the tab that opens it, its search field, the folder tree
// it lists with the field empty and the matching files it lists for a typed query.

import { selectedFileTab } from "./fixture-project.mjs";

/** The tab that opens the pop-up ("More documents" while it does not name the shown file). */
export const DOCUMENTS_SWITCHER = 'button[aria-label="More documents"], button.file-strip-switcher';
export const DOCUMENTS_POPOVER = ".documents-popover";
export const DOCUMENTS_INPUT = ".documents-popover-input";

/** Whether the pop-up is on screen. */
const popoverOpen = (window) => window.evaluate(`document.querySelector(${JSON.stringify(DOCUMENTS_POPOVER)}) !== null`);

/** Opens the Documents pop-up with its tab and waits for its search field; leaves it as it is when it is open. */
export async function openDocumentsPopover(window) {
  if (!(await popoverOpen(window))) await window.click(DOCUMENTS_SWITCHER);
  await window.waitForSelector(DOCUMENTS_INPUT);
}

/** Closes the pop-up with Escape (the first Escape only clears a typed query) and waits until it is gone. */
export async function closeDocumentsPopover(window) {
  await window.waitUntil("the Documents pop-up to close", async () => {
    if (!(await popoverOpen(window))) return true;
    await window.press("Escape");
    return false;
  });
}

/**
 * Types `query` into the open pop-up's search field (the whole value at once, as React needs it:
 * the native setter, then a bubbling `input` event). An empty query brings the tree back.
 */
export async function typeDocumentQuery(window, query) {
  await window.waitForSelector(DOCUMENTS_INPUT);
  await window.evaluate(`(() => {
    const input = document.querySelector(${JSON.stringify(DOCUMENTS_INPUT)});
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(input, ${JSON.stringify(query)});
    input.dispatchEvent(new Event("input", { bubbles: true }));
  })()`);
}

/**
 * The rows of the open pop-up's tree (the field empty), in order: `path` (specification-relative),
 * `name`, `kind` ("file" or "folder"), `expanded` (folders only), `shown` (the document the tab
 * names) and `recent` (the row is in the Recent group; the same path can also be in the tree).
 */
export function listedDocuments(window) {
  return window.evaluate(`[...document.querySelectorAll('${DOCUMENTS_POPOVER} [role="tree"] .document-tree-row')].map((row) => ({
    path: row.title,
    name: row.querySelector(".document-tree-name").textContent,
    kind: row.hasAttribute("aria-expanded") ? "folder" : "file",
    expanded: row.getAttribute("aria-expanded") === "true",
    shown: row.getAttribute("aria-current") === "page",
    recent: row.closest('[role="group"]')?.getAttribute("aria-label") === "Recent",
  }))`);
}

/** The rows of the open pop-up's search results, best first: `path`, `name` and `folder` (the dimmed folder, "" at the top level). */
export function matchingDocuments(window) {
  return window.evaluate(`[...document.querySelectorAll('${DOCUMENTS_POPOVER} [role="listbox"] .document-tree-row')].map((row) => ({
    path: row.title,
    name: row.querySelector(".document-tree-name").textContent,
    folder: row.querySelector(".document-tree-detail")?.textContent ?? "",
  }))`);
}

/** Searches the open pop-up for `query` and returns the matching documents (see `matchingDocuments`), leaving the query typed. */
export async function searchDocuments(window, query) {
  await typeDocumentQuery(window, query);
  await window.waitForSelector(`${DOCUMENTS_POPOVER} [role="listbox"]`);
  return matchingDocuments(window);
}

/**
 * Opens the document at the specification-relative `path`: opens the pop-up, searches for the path
 * and clicks the result whose path it is, in the page (a pop-up that has just opened may still be
 * placing itself, and a real click at its first position misses). The choice is made again, up to
 * three times, when the first did not switch the document (a pop-up that is still opening can lose
 * it). Returns at once when the tab already names the document.
 */
export async function chooseDocument(window, path) {
  for (let attempt = 1; attempt <= 3; attempt += 1) {
    if ((await selectedFileTab(window))?.includes(path)) return;
    await openDocumentsPopover(window);
    await typeDocumentQuery(window, path);
    await window.waitUntil(`the document ${JSON.stringify(path)} among the matches`, () =>
      window.evaluate(`(() => {
        const row = [...document.querySelectorAll('${DOCUMENTS_POPOVER} [role="listbox"] [role="option"]')]
          .find((option) => option.title === ${JSON.stringify(path)});
        if (row === undefined) return false;
        row.click();
        return true;
      })()`),
    );
    try {
      await window.waitUntil(`${path} to be the shown document`, async () => (await selectedFileTab(window))?.includes(path), { timeout: 5_000 });
      await window.waitUntil("the Documents pop-up to close", async () => !(await popoverOpen(window)));
      return;
    } catch (error) {
      if (attempt === 3) throw error;
    }
  }
}
