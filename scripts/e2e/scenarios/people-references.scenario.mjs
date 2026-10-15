// SPEC-018 T11 (REQ-121), two apps: `#REQ` in a shared discussion lists the requirements, a chosen one
// is a chip in the composer and in the sent message (also on the guest, resolved against its own copy),
// and a click on the chip opens the document that holds it, scrolled to the heading. See people-steps.mjs.

import { PANEL_THREAD, selectedFileTab, setMessageMode } from "./fixture-project.mjs";
import {
  choosePopupOption,
  clickInTranscript,
  COMPOSER,
  composerFacts,
  must,
  openDiscussion,
  openSharedDiscussion,
  popupOptions,
  resize,
  SHARED_MARK,
  shots,
  THREAD_FRAME,
  withPeopleSession,
} from "./people-steps.mjs";

export const name = "people-references";
export const description = "two apps: # references to requirements, the chip in the composer and the transcript, a click opening the document at the heading";

const MAIN_READER_FRAME = "main.reader iframe.content-surface-frame";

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

    await part("T11 a click on the chip opens the document that holds it at its heading", async () => {
      // Short enough that requirements.md overflows the reader, so REQ-002 can reach its top.
      await host.send("Emulation.setDeviceMetricsOverride", { width: 1200, height: 460, deviceScaleFactor: 1, mobile: false });
      try {
        // From Design, Requirements comes up.
        await host.clickByName("Design", { role: "tab" });
        await host.waitUntil("the Design tab", async () => (await selectedFileTab(host)) === "Design");
        await clickInTranscript(host, "a.peer-ref");
        await host.waitUntil("the chip to open requirements.md", async () => (await selectedFileTab(host)) === "Requirements", { timeout: 20_000 });
        await host.waitUntil("the reader to show requirements.md", () =>
          host.evaluateInFrame(MAIN_READER_FRAME, `document.querySelector("h1")?.textContent.includes("E2E-001 Reading fixture") ?? false`),
        { timeout: 20_000 });
        // The reader's scroller moves, not the frame: the heading's offset is the frame's top in the
        // scroller plus the heading's top in the frame.
        const placement = async () => {
          const frame = await host.evaluate(`(() => {
            const frame = document.querySelector(${JSON.stringify(MAIN_READER_FRAME)});
            const scroller = frame.closest(".content-surface-scroller");
            return { top: frame.getBoundingClientRect().top - scroller.getBoundingClientRect().top, scrollTop: scroller.scrollTop };
          })()`);
          const heading = await host.evaluateInFrame(MAIN_READER_FRAME, `(() => {
            const element = [...document.querySelectorAll("h1, h2, h3")].find((candidate) => candidate.textContent.trim().startsWith("REQ-002"));
            return element === undefined ? null : element.getBoundingClientRect().top;
          })()`);
          return heading === null ? null : { offset: Math.round(frame.top + heading), scrollTop: Math.round(frame.scrollTop) };
        };
        const atHeading = await host.waitUntil("the reader to scroll to the REQ-002 heading", async () => {
          const shown = await placement();
          return shown !== null && shown.scrollTop > 0 && shown.offset >= -24 && shown.offset <= 120 ? shown : null;
        }, { timeout: 10_000 }).catch(() => null);
        await host.screenshot("t11-06-document-opened");
        const last = atHeading ?? (await placement());
        must(atHeading !== null, `After the chip opened requirements.md the REQ-002 heading is ${last === null ? "not in the reader" : `${String(last.offset)} px below the reader's top (scrolled ${String(last.scrollTop)} px)`}; expected it within 120 px of the top.`);
        note(`T11 the chip opened requirements.md at REQ-002 (${String(atHeading.offset)} px below the top, scrolled ${String(atHeading.scrollTop)} px).`);
      } finally {
        await resize(host, 1200);
      }
    });
  });
}
