import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { addFixtureProject, FIXTURE_SPECIFICATION } from "./fixture-project.mjs";
import { DESIGN_BAR, DESIGN_BUTTON, designElementPoint, inDesign, openDesign } from "./design-steps.mjs";

export const name = "design-navigation";
export const description = "follows HTML links with a single click in Read and Design mode, lands at the fragment, and refuses links outside the specification";

const first = "designs/first.html";

async function clickLink(window, selector) {
  const { x, y } = await designElementPoint(window, selector);
  await window.clickAt(x, y);
}

async function waitForPage(window, title) {
  await window.waitUntil(`the HTML document ${title}`, () =>
    inDesign(window, `document.title === ${JSON.stringify(title)}`).catch(() => false),
  );
}

export async function run(app) {
  const { projectDirectory, window } = app;
  const specification = join(projectDirectory, ".specs", FIXTURE_SPECIFICATION);
  mkdirSync(join(specification, "designs"), { recursive: true });
  mkdirSync(join(specification, "pages"), { recursive: true });
  writeFileSync(join(specification, first), `<!doctype html><title>First</title>
    <a id="receipt" href="../pages/receipt%20page.htm#paid">Open receipt</a>
    <a id="outside" href="../../../outside.html">Outside the specification</a>
    <a id="missing" href="missing.html">Missing page</a>`);
  writeFileSync(join(specification, "pages", "receipt page.htm"), `<!doctype html><title>Receipt</title>
    <div style="height: 1600px"></div><h1 id="paid">Paid</h1>
    <a id="back" href="../designs/first.html">Back to first</a>`);
  writeFileSync(join(projectDirectory, "outside.html"), "<!doctype html><title>Outside</title>");
  await addFixtureProject(app);
  await openDesign(window, first);
  await waitForPage(window, "First");

  await clickLink(window, "#receipt");
  await waitForPage(window, "Receipt");
  await window.waitUntil("the reader to show the paid fragment", () =>
    inDesign(window, `location.hash === "#paid" && scrollY > 100`),
  );
  await window.waitForSelector(`${DESIGN_BUTTON}:not([data-active])`);
  await window.screenshot("01-linked-receipt-in-read");
  await clickLink(window, "#back");
  await waitForPage(window, "First");

  await window.click(`${DESIGN_BUTTON} > .ps-button`);
  await window.waitForSelector(DESIGN_BAR);
  await window.clickByName("Interact", { role: "button" });
  await clickLink(window, "#receipt");
  await waitForPage(window, "Receipt");
  const interact = `${DESIGN_BAR} button[aria-label="Interact"][aria-pressed="true"]`;
  await window.waitForSelector(interact);
  await window.waitUntil("the design to show the paid fragment", () =>
    inDesign(window, `location.hash === "#paid" && scrollY > 100`),
  );
  await window.screenshot("02-linked-receipt-in-design");
  await clickLink(window, "#back");
  await waitForPage(window, "First");
  await window.waitForSelector(interact);

  await clickLink(window, "#outside");
  await window.waitForSelector(".design-link-target");
  await waitForPage(window, "First");
  await window.press("Escape");
  await window.waitUntil("the link target to close", () =>
    window.evaluate(`document.querySelector(".design-link-target") === null`),
  );
  await clickLink(window, "#missing");
  await window.waitForText("Link couldn’t be opened");
  await waitForPage(window, "First");
  await window.screenshot("03-unavailable-destination");
}
