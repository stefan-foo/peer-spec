// A project discussion opened in its own window closes with its project (the specification discussion's
// window already does): the window is another page of the same app, so it is read through the browser's
// targets.

import { StepFailure } from "../window.mjs";
import { installFakeProvider } from "./fake-provider.mjs";
import { addFixtureProject, FIXTURE_PROJECT_NAME } from "./fixture-project.mjs";

export const name = "project-discussion-window";
export const description =
  "post a project discussion, open it in its own window, close the project, and check that the window closes";

const THREAD = "section.home-project-thread";
const COMMENT = "Does the window close with its project?";

/** The app's pages (the main window and each discussion window) with the part of the page that tells them apart. */
async function pages(app) {
  const { targetInfos } = await app.connection.send("Target.getTargets");
  const result = [];
  for (const target of targetInfos.filter((candidate) => candidate.type === "page")) {
    const { sessionId } = await app.connection.send("Target.attachToTarget", { targetId: target.targetId, flatten: true });
    const { result: value } = await app.connection.send(
      "Runtime.evaluate",
      { expression: `document.querySelector("main.discussion-window") !== null`, returnByValue: true },
      sessionId,
    );
    result.push({ targetId: target.targetId, discussionWindow: value.value === true });
    await app.connection.send("Target.detachFromTarget", { sessionId });
  }
  return result;
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await window.waitForSelector(".home-start-composer");
  // The start composer addresses the agent, so Send needs one.
  await installFakeProvider(app, JSON.stringify({ answer: "It does." }));
  await window.click(".home-start-composer textarea");
  await window.type(COMMENT);
  await window.waitUntil("Send to be available", () =>
    window.evaluate(`document.querySelector('.home-start-composer button[aria-label^="Send"]')?.disabled === false`),
  );
  await window.press("Enter");
  await window.waitForSelector(THREAD, { timeout: 20_000 });
  // The thread's composer and read state settle before the window opens, so the window shows it whole.
  await new Promise((resolve) => setTimeout(resolve, 1_500));
  await window.click(`${THREAD} button[aria-label="Discussion actions"]`);
  await window.clickByName("Open in window", { role: "menuitem" });
  await window.waitUntil("the discussion window to open", async () => (await pages(app)).some((page) => page.discussionWindow), {
    timeout: 20_000,
  });

  await window.click(`[role=treeitem] button[aria-label="Actions for ${FIXTURE_PROJECT_NAME}"]`);
  await window.waitForSelector(".ps-menu");
  await window.evaluate(`[...document.querySelectorAll(".ps-menu-item")].find((item) => item.textContent.startsWith("Close project")).click()`);
  await window.waitUntil("the project to close", () => window.evaluate(`document.querySelector("[role=treeitem]") === null`), {
    timeout: 20_000,
  });
  try {
    await window.waitUntil("the project's discussion window to close", async () => !(await pages(app)).some((page) => page.discussionWindow), {
      timeout: 20_000,
    });
  } catch {
    throw new StepFailure("The project discussion's window stayed open after its project was closed.");
  }
}
