// SPEC-016 REQ-107 on the real window: the scripted provider modifies one file, adds one, deletes
// one and renames one in the turn's workspace; the core derives the proposal. The change card lists
// the four files; the review starts from it (Open in review, In document, SPEC-020 D8). The bar steps
// over the whole-file blocks, a deleted file's open document shows its pending removal, the full
// review names each kind, Accept all installs them (an added file offered to open, the deleted
// document closed), and Revert restores the specification.
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { fixtureSpecification, openRequestThread, requestEdit, reviewInDocument } from "./agent-edit.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import {
  addFixtureProject,
  openFixtureDocument,
  PANEL_LIST,
  PANEL_THREAD,
  pinDiscussionsPanel,
  READER_FRAME,
  showDiscussionsPanel,
  showPanelList,
} from "./fixture-project.mjs";

export const name = "review-added-deleted";
export const description =
  "review a modified, an added, a deleted and a renamed file as blocks (bar steps, pending removal, full review), Accept all with the new file offered, then Revert";

const BAR = ".reader-review-bar";
const FILE_ROW = `${BAR} .reader-review-file`;

export async function run(app) {
  const { window } = app;
  const folder = join(
    app.projectDirectory,
    ".specs",
    "E2E-001-reading-fixture",
  );
  const read = (file) => readFileSync(join(folder, file), "utf8");
  await addFixtureProject(app);
  await openFixtureDocument(
    window,
    "requirements.md",
    "E2E-001 Reading fixture",
  );
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  const specification = await fixtureSpecification(window);
  const original = {
    requirements: read("requirements.md"),
    design: read("design.md"),
    tasks: read("tasks.md"),
  };
  const revised = `${original.requirements}\n## Scope\n\nReviewed as blocks.\n`;
  await installFakeProvider(
    app,
    JSON.stringify({
      answer: "Files changed in the workspace.",
      proposal: {
        rationale: "Change, add, delete and rename files together.",
      },
    }),
    {
      workspaceSteps: [
        { write: { path: "requirements.md", contents: revised } },
        {
          write: {
            path: "decision.md",
            contents: "# Decision\n\nReview whole files as one block.\n",
          },
        },
        { delete: "tasks.md" },
        { rename: { from: "design.md", to: "architecture.md" } },
      ],
    },
  );
  const { conversationId } = await requestEdit(
    window,
    specification.id,
    "Change, add, delete and rename files.",
    "Whole-file review",
  );

  // The change is one card listing all four files with their counts; the document shows nothing of it
  // until the review starts (D8).
  await openRequestThread(window, "Whole-file review");
  const rows = await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${PANEL_THREAD} .change-card-file-row`)})].map((row) => row.querySelector(".change-card-path")?.textContent)`);
  if (rows.toSorted().join() !== "architecture.md,decision.md,requirements.md,tasks.md") {
    throw new StepFailure(`The change card lists ${JSON.stringify(rows)}; expected the four files.`);
  }
  if (await window.evaluate(`document.querySelector('[role=toolbar][aria-label="Review suggestions"]') !== null`)) {
    throw new StepFailure("The review bar shows before a review was started.");
  }
  await shot(window, "00-change-card");

  // One passage in the document and three whole-file blocks; a rename is one block.
  await reviewInDocument(window, "requirements.md");
  await waitForBar(window, (text) => text.includes("4 left"));
  await shot(window, "01-review-pill");

  // The review opens on the passage; the bar then steps over the blocks in path order: architecture.md, decision.md, tasks.md.
  await expectPosition(window, "Change 1 of 4");
  await step(window);
  await expectPosition(window, "Change 2 of 4");
  await expectFileRow(window, "Renamed from design.md", "architecture.md");
  await shot(window, "02-renamed-file");
  await step(window);
  await expectFileRow(window, "New file", "decision.md");
  await shot(window, "03-new-file");
  await step(window);
  await expectFileRow(window, "Deleted file", "tasks.md");
  // The deleted file's document opens and shows its pending removal.
  await window.waitForText(
    "Accepting the pending suggestion removes this document.",
  );
  await shot(window, "04-pending-removal");

  // The full review names each kind and shows the whole text of an added file; in both appearances.
  const first = await theme(window);
  await fullReview(window);
  await setTheme(window, first === "dark" ? "Light" : "Dark");
  await shot(window, "04b-pending-removal");
  await fullReview(window);
  await setTheme(window, first === "dark" ? "Dark" : "Light");

  // Accept all takes the four blocks; the files change as the proposal says.
  await window.clickByName(
    "Accept all 4 changes in 4 files in this specification",
    { role: "button" },
  );
  await window.waitUntil(
    "the accepted files on disk",
    () =>
      existsSync(join(folder, "decision.md")) &&
      !existsSync(join(folder, "tasks.md")),
    { timeout: 30_000 },
  );
  if (read("requirements.md") !== revised)
    throw new StepFailure("requirements.md does not hold the accepted text.");
  if (
    existsSync(join(folder, "design.md")) ||
    read("architecture.md") !== original.design
  )
    throw new StepFailure("The rename was not installed whole.");
  // The new document is offered, and the deleted document is no longer open.
  await window.waitForText("decision.md", { timeout: 20_000 });
  await window.waitForName("Open decision.md", { role: "button" });
  await window.waitUntil("the deleted tab to close", () =>
    window.evaluate(
      `![...document.querySelectorAll('.file-strip [role="tab"]')].some((tab) => tab.textContent === "Tasks")`,
    ),
  );
  await shot(window, "08-accepted-new-file-offered");
  await window.clickByName("Open decision.md", { role: "button" });
  await window.waitUntil("the new document to open", () =>
    window.evaluateInFrame(
      READER_FRAME,
      "document.querySelector('h1')?.textContent.includes('Decision') ?? false",
    ),
  );
  await shot(window, "09-new-document-open");

  // Revert: the thread's card reads Accepted with Revert enabled; reverting restores every file.
  const proposals = await invoke(window, "list_proposals", {
    conversation_id: conversationId,
    after_ordinal: 0,
  });
  const applied = proposals.find((proposal) => proposal.status === "Accepted");
  if (applied === undefined)
    throw new StepFailure("The accepted proposal is not listed.");
  const revertibility = await invoke(window, "proposal_revertibility", {
    proposal_id: applied.proposal_id,
  });
  if (revertibility !== "Revertible")
    throw new StepFailure(
      `The accepted proposal is not revertible: ${JSON.stringify(revertibility)}.`,
    );
  await showPanelList(window);
  await window.click(`${PANEL_LIST} .discussion-row`);
  await window.waitForSelector(PANEL_THREAD);
  await window.waitForName("Revert", { role: "button" });
  await window.waitUntil("Revert to be enabled", () =>
    window.evaluate(
      `[...document.querySelectorAll("${PANEL_THREAD} .proposal-card button")].some((button) => button.textContent.trim() === "Revert" && !button.disabled)`,
    ),
  );
  await shot(window, "10-thread-with-revert");
  await window.clickByName("Revert", { role: "button" });
  await window.waitUntil(
    "the specification to be restored",
    () =>
      existsSync(join(folder, "tasks.md")) &&
      existsSync(join(folder, "design.md")) &&
      !existsSync(join(folder, "decision.md")) &&
      !existsSync(join(folder, "architecture.md")),
    { timeout: 30_000 },
  );
  if (
    read("requirements.md") !== original.requirements ||
    read("design.md") !== original.design ||
    read("tasks.md") !== original.tasks
  ) {
    throw new StepFailure(
      "The reverted files differ from the original specification.",
    );
  }
  // The reverted suggestion reads Reverted and no longer offers Revert; the revert itself (an
  // accepted suggestion of the thread) does, once the core confirms it.
  const cardState = () =>
    window.evaluate(`[...document.querySelectorAll("${PANEL_THREAD} .proposal-card")].map((card) => ({
    text: card.querySelector(".change-card-header, .proposal-record")?.textContent ?? "",
    revert: [...card.querySelectorAll("button")].some((button) => button.textContent.trim() === "Revert"),
  }))`);
  await window.waitUntil(
    "the reverted suggestion to read Reverted",
    async () => {
      const cards = await cardState();
      return (
        cards.length === 2 &&
        cards[0].text.includes("Reverted") &&
        !cards[0].revert &&
        cards[1].text.includes("Accepted") &&
        cards[1].revert
      );
    },
    { timeout: 20_000 },
  );
  await shot(window, "11-reverted");
  const notices = await window.evaluate(
    `[...document.querySelectorAll(".content-surface-diagnostics")].map((notice) => notice.innerText).join(" | ")`,
  );
  if (notices !== "")
    throw new StepFailure(`The reader shows diagnostics: ${notices}`);
}

const theme = (window) =>
  window.evaluate(`document.documentElement.dataset.theme ?? "dark"`);

/** A screenshot named for the current appearance. */
async function shot(window, name) {
  await window.screenshot(`${name}-${await theme(window)}`);
}

/** Chooses the appearance in Settings > General and returns to the workspace. */
async function setTheme(window, appearance) {
  await window.press(",", { ctrl: true });
  await window.waitForSelector(".settings-view");
  await window.clickByName("General", { role: "option" });
  await window.clickByName(appearance, { role: "radio" });
  await window.waitUntil(
    `the window theme to be ${appearance}`,
    async () => (await theme(window)) === appearance.toLowerCase(),
  );
  await window.press("Escape");
  await window.waitUntil("Settings to close", () =>
    window.evaluate(`document.querySelector(".settings-view") === null`),
  );
}

/** Opens the full review from the focused whole-file row and looks at each kind, then closes it. */
async function fullReview(window) {
  await window.click(`${FILE_ROW} button`);
  await window.waitForName("Suggested changes", { role: "dialog" });
  await selectFile(window, "decision.md");
  await window.waitUntil("the added file's text", () =>
    window.evaluate(
      `document.querySelector('dialog .proposal-whole-file[data-change="Added"]')?.textContent.includes("Review whole files as one block.") ?? false`,
    ),
  );
  await window.waitForText("New file");
  await shot(window, "05-full-review-added");
  await selectFile(window, "tasks.md");
  await window.waitUntil("the deleted file's text", () =>
    window.evaluate(
      `document.querySelector('dialog .proposal-whole-file[data-change="Deleted"]') !== null`,
    ),
  );
  await shot(window, "06-full-review-deleted");
  await selectFile(window, "architecture.md (renamed from design.md)");
  await window.waitForText("Renamed from design.md");
  await shot(window, "07-full-review-renamed");
  await window.clickByName("Close", { role: "button" });
  await window.waitUntil("the dialog to close", () =>
    window.evaluate("document.querySelector('dialog[open]') === null"),
  );
}

function barText(window) {
  return window.evaluate(
    `document.querySelector(${JSON.stringify(BAR)})?.innerText ?? ""`,
  );
}

async function waitForBar(window, accept) {
  await window.waitUntil(
    "the review pill text",
    async () => accept(await barText(window)),
    { timeout: 30_000 },
  );
}

async function step(window) {
  await window.clickByName("Next suggested change", { role: "button" });
}

async function expectPosition(window, text) {
  await window.waitUntil(
    `the position ${text}`,
    async () =>
      (await window.evaluate(
        "document.querySelector('.reader-review-position')?.textContent ?? ''",
      )) === text,
  );
}

async function expectFileRow(window, kind, path) {
  await window.waitUntil(`the ${kind} row for ${path}`, () =>
    window.evaluate(`(() => {
    const row = document.querySelector(${JSON.stringify(FILE_ROW)});
    return row !== null && row.querySelector('.reader-review-file-kind')?.textContent === ${JSON.stringify(kind)} &&
      row.querySelector('.reader-review-file-path')?.textContent === ${JSON.stringify(path)};
  })()`),
  );
}

/** Chooses a file in the full review's pop-up (a native select). */
async function selectFile(window, label) {
  await window.evaluate(`(() => {
    const select = document.querySelector('dialog select[aria-label="File"]');
    const option = [...select.options].find((candidate) => candidate.textContent === ${JSON.stringify(label)});
    if (option === undefined) throw new Error("No file option " + ${JSON.stringify(label)} + " in " + [...select.options].map((o) => o.textContent).join(", "));
    const setter = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value").set;
    setter.call(select, option.value);
    select.dispatchEvent(new Event("change", { bubbles: true }));
  })()`);
}
