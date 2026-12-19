// Drives the mounted composer without a microphone, network, speech pack or agent.
import { StepFailure } from "../window.mjs";
import { invoke } from "./fake-provider.mjs";
import {
  addFixtureProject,
  openFixtureDocument,
  PANEL,
  PANEL_LIST,
  PANEL_THREAD,
  READER_FRAME,
  setRecipient,
  showDiscussionsPanel,
  showPanelList,
} from "./fixture-project.mjs";

export const name = "dictation";
export const description = "dictation replaces the selection and restores the caret; cancelled or late results never edit either draft";

const INPUT = `${PANEL_THREAD} .composer textarea`;

// Evaluated in the trusted test window only. Capture the exact calls and deliberately allow
// stale results after abort, so the mounted UI has to reject them itself.
function installTestSpeech() {
  const sessions = [];
  let installed = false;
  Object.defineProperty(navigator, "language", { configurable: true, value: "qaa" });
  class TestSpeech {
    get processLocally() { return this.local === true; }
    set processLocally(value) { this.local = value; }
    static async available(options) {
      if (!options.processLocally) throw new Error("The composer requested cloud recognition.");
      return installed ? "available" : "downloadable";
    }
    static async install() {
      await new Promise(resolve => { window.finishTestPackInstall = resolve; });
      installed = true;
      return true;
    }
    start() {
      if (!this.processLocally) throw new Error("Local capture was not selected.");
      if (!this.continuous) throw new Error("The composer stopped at the first speech pause.");
      // Capture callbacks at start to simulate events already queued when abort detaches them.
      this.receive = this.onresult;
      this.complete = this.onend;
      this.results = [];
      sessions.push(this);
    }
    stop() { this.finished = true; this.deliver("words"); }
    abort() { this.aborted = true; }
    hear(text) {
      this.results.push({ isFinal: true, 0: { transcript: text } });
      this.receive({ results: this.results });
    }
    deliver(text) {
      this.hear(text);
      this.complete();
    }
  }
  Object.defineProperty(window, "SpeechRecognition", { configurable: true, value: TestSpeech });
  window.testDictationSessions = sessions;
  window.dispatchEvent(new Event("languagechange"));
}

const textIs = (window, text) => window.waitUntil(`composer text ${JSON.stringify(text)}`, () =>
  window.evaluate(`document.querySelector(${JSON.stringify(INPUT)})?.value === ${JSON.stringify(text)}`));

async function begin(window, count) {
  const iconOnly = await window.evaluate(`(() => {
    const button = document.querySelector('button[aria-label="Dictate"]');
    return button?.textContent.trim() === "" && !!button.querySelector('svg[aria-hidden="true"]');
  })()`);
  if (!iconOnly) throw new StepFailure("The idle dictation control does not show a microphone icon with an accessible name.");
  await window.clickByName("Dictate", { role: "button" });
  await window.waitUntil("the next local dictation to start", () => window.evaluate(`window.testDictationSessions.length === ${count}`));
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  const protectedFrame = await window.evaluateInFrame(READER_FRAME, `(() => {
    const policy = document.permissionsPolicy ?? document.featurePolicy;
    return policy.allowsFeature("microphone") === false && policy.allowsFeature("on-device-speech-recognition") === false;
  })()`);
  if (!protectedFrame) throw new StepFailure("The reader frame's permissions policy allowed microphone or local speech.");
  if (await invoke(window, "available_windows_dictation_language", { language: "qaa" }) !== null)
    throw new StepFailure("Expected no installed Windows recognizer for the test's private-use language.");
  await window.evaluate(`(${installTestSpeech.toString()})()`);
  await showDiscussionsPanel(window);
  await showPanelList(window);

  // A real posted discussion supplies a second composer for the navigation check.
  await window.click(`${PANEL} .discussion-start-field`);
  await window.waitForSelector(`${INPUT}:focus`);
  await window.type("Posted dictation fixture");
  await setRecipient(window, PANEL_THREAD, "chat");
  await window.click(INPUT);
  await window.press("Enter");
  await window.waitUntil("the fixture to be posted", () => window.evaluateInFrame(
    `${PANEL_THREAD} iframe.content-surface-frame`, 'document.body.innerText.includes("Posted dictation fixture")'));
  await showPanelList(window);
  await window.click(`${PANEL} .discussion-start-field`);
  await window.waitForSelector(`${INPUT}:focus`);
  await window.type("Keep old tail");
  await textIs(window, "Keep old tail");
  const mic = `${PANEL_THREAD} button[aria-label="Dictate"]`;
  await window.waitUntil("the disabled microphone to explain the missing pack", () => window.evaluate(
    `document.querySelector(${JSON.stringify(mic)})?.getAttribute("aria-description")?.includes("Install a speech pack in Settings")`));
  const box = await window.evaluate(`(() => {
    const mic = document.querySelector(${JSON.stringify(mic)});
    mic.click();
    const box = mic.getBoundingClientRect();
    return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  })()`);
  await window.hoverAt(box.x, box.y);
  await window.waitUntil("the microphone's settings tooltip on hover", () => window.evaluate(
    'document.querySelector(\'[role="tooltip"]\')?.textContent.includes("Settings → General → Dictation")'));
  if (await window.evaluate(`window.testDictationSessions.length || /Install speech pack|Use Windows speech/.test(document.querySelector(${JSON.stringify(PANEL_THREAD)}).innerText)`))
    throw new StepFailure("The unavailable microphone started recording or added setup controls to the composer.");
  await window.screenshot("00-missing-pack-tooltip");
  await window.press(",", { ctrl: true });
  await window.waitForSelector(".settings-view");
  await window.waitUntil("the speech pack installation action in General settings", () => window.evaluate(
    '[...document.querySelectorAll(".settings-view button")].some(button => button.textContent === "Install speech pack" && !button.disabled)'));
  await window.evaluate('[...document.querySelectorAll(".settings-section")].find(section => section.querySelector("h3")?.textContent === "Dictation")?.scrollIntoView({block:"center"})');
  await window.screenshot("00-missing-pack-settings");
  await window.clickByName("Install speech pack", { role: "button" });
  await window.waitUntil("the pending pack to show activity and elapsed time", () => window.evaluate(
    `document.querySelector('.settings-view [role="progressbar"][aria-label="Speech pack installation"]') &&
     Array.from(document.querySelectorAll('.settings-view [role="timer"]')).some(timer =>
       timer.textContent.includes('elapsed') && timer.textContent !== '0:00 elapsed')`));
  await window.screenshot("00-installing-pack-settings");
  await window.evaluate("window.finishTestPackInstall()");
  await window.waitUntil("Settings to confirm the installed test pack", () => window.evaluate(
    'document.querySelector(".settings-view")?.innerText.includes("On-device speech pack installed")'));
  await window.screenshot("00-installed-pack-settings");
  await window.clickByName("Back", { role: "button" });
  await window.waitUntil("the mounted microphone to become available", () => window.evaluate(
    `document.querySelector(${JSON.stringify(mic)})?.getAttribute("aria-disabled") === null`));
  await textIs(window, "Keep old tail");
  await window.evaluate(`document.querySelector(${JSON.stringify(INPUT)}).setSelectionRange(5, 8)`);
  await window.screenshot("01-composer-microphone");
  await begin(window, 1);
  await window.screenshot("02-dictation-listening");
  await window.evaluate('window.testDictationSessions[0].hear("new")');
  await textIs(window, "Keep old tail");
  await window.clickByName("Stop dictation", { role: "button" });
  await textIs(window, "Keep new words tail");
  const caretRestored = await window.evaluate(`(() => {
    const input = document.querySelector(${JSON.stringify(INPUT)});
    return window.testDictationSessions[0].finished && document.activeElement === input
      && input.selectionStart === 14 && input.selectionEnd === 14;
  })()`);
  if (!caretRestored) throw new StepFailure("Finished dictation did not restore the caret after the replacement.");

  await begin(window, 2);
  await window.clickByName("Cancel dictation", { role: "button" });
  await window.waitUntil("explicit cancellation to abort capture", () => window.evaluate("window.testDictationSessions[1].aborted"));
  await window.evaluate('window.testDictationSessions[1].deliver("stale cancellation")');
  await textIs(window, "Keep new words tail");

  await begin(window, 3);
  await showPanelList(window);
  await window.waitUntil("leaving the composer to abort capture", () => window.evaluate("window.testDictationSessions[2].aborted"));
  await window.click(`${PANEL_LIST} .discussion-row[data-scope="Global"]:not([data-draft])`);
  await textIs(window, "");
  await window.evaluate('window.testDictationSessions[2].deliver("late navigation result")');
  await textIs(window, "");
  await showPanelList(window);
  await window.click(`${PANEL} .discussion-start-field`);
  await textIs(window, "Keep new words tail");
}
