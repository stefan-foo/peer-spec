// SPEC-018 T11 (REQ-119), two apps: `#REQ` in a shared discussion lists the requirements, a chosen one
// is a chip in the composer and in the sent message (also on the guest, resolved against its own copy),
// and a click on the chip opens the document that holds it. See people-steps.mjs.

import { PANEL_THREAD, READER_FRAME, selectedFileTab, setMessageMode } from "./fixture-project.mjs";
import {
  choosePopupOption,
  clickInTranscript,
  COMPOSER,
  composerFacts,
  must,
  openDiscussion,
  openSharedDiscussion,
  popupOptions,
  SHARED_MARK,
  shots,
  THREAD_FRAME,
  withPeopleSession,
} from "./people-steps.mjs";

export const name = "people-references";
export const description = "two apps: # references to requirements, the chip in the composer and the transcript, a click opening the document";

const showsChip = (window) =>
  window.evaluateInFrame(THREAD_FRAME, `[...document.querySelectorAll("a.peer-ref")].some((link) => link.textContent.includes("REQ-002"))`);

export async function run(app) {
  await withPeopleSession(app, name, async (session) => {
    const { host, guest, part, note } = session;
    await openSharedDiscussion(session);

    await part("T11 '#REQ' lists the requirements and a chosen one is a chip in the message box", async () => {
      await setMessageMode(host, PANEL_THREAD, "comment");
      await host.click(`${COMPOSER} textarea`);
      await host.type("See #REQ");
      const options = await host.waitUntil("the # list", async () => {
        const rows = await popupOptions(host);
        return rows.length > 0 ? rows : null;
      });
      const names = options.map((entry) => entry.name);
      must(names.includes("REQ-001") && names.includes("REQ-002"), `The # list offers ${JSON.stringify(names)}; expected REQ-001 and REQ-002.`);
      await host.screenshot("t11-01-reference-list");
      await choosePopupOption(host, "REQ-002");
      await host.type(" is the one to change");
      const chip = await host.waitUntil("the reference chip in the message box", async () => {
        const facts = await composerFacts(host);
        return facts.references.length === 1 ? facts : null;
      });
      must(chip.references[0].includes("REQ-002"), `The chip reads ${JSON.stringify(chip.references)}.`);
      await host.screenshot("t11-02-reference-chip-in-composer");
    });

    await part("T11 the sent message shows the chip on both sides", async () => {
      await host.press("Enter");
      await host.waitUntil("the transcript to show the chip", () => showsChip(host), { timeout: 30_000 });
      await host.screenshot("t11-03-reference-chip-in-transcript");
      await shots(host, "t11-04-transcript-with-chip");
      // The guest resolves the reference against its own copy and shows the same chip.
      await openDiscussion(guest, SHARED_MARK);
      await guest.waitUntil("the guest's transcript to show the chip", () => showsChip(guest), { timeout: 30_000 });
      await guest.screenshot("guest-t11-05-reference-chip");
    });

    await part("T11 a click on the chip opens the document that holds it", async () => {
      // From Design, Requirements comes up.
      await host.clickByName("Design", { role: "tab" });
      await host.waitUntil("the Design tab", async () => (await selectedFileTab(host)) === "Design");
      await clickInTranscript(host, "a.peer-ref");
      await host.waitUntil("the chip to open requirements.md", async () => (await selectedFileTab(host)) === "Requirements", { timeout: 20_000 });
      await host.waitUntil("the reader to show requirements.md", () =>
        host.evaluateInFrame(READER_FRAME, `document.querySelector("h1")?.textContent.includes("E2E-001 Reading fixture") ?? false`),
      { timeout: 20_000 });
      const heading = await host.evaluateInFrame(READER_FRAME, `(() => {
        const element = [...document.querySelectorAll("h1, h2, h3")].find((candidate) => candidate.textContent.trim().startsWith("REQ-002"));
        const scroller = document.scrollingElement;
        if (element === undefined) return null;
        const rect = element.getBoundingClientRect();
        return { top: Math.round(rect.top), scrollTop: Math.round(scroller.scrollTop), visible: rect.top >= 0 && rect.bottom <= innerHeight };
      })()`);
      note(`T11 after the chip opened requirements.md the REQ-002 heading is ${heading === null ? "not found in the reader" : `${heading.visible ? "in view" : "out of view"} (top ${String(heading.top)} px, scrolled ${String(heading.scrollTop)} px); scrolling to it is not claimed by the documentation ("revealing the heading ... not yet")`}.`);
      await host.screenshot("t11-06-document-opened");
    });
  });
}
