// Drives the mounted composer without a microphone, network, speech pack or agent.
import { StepFailure } from "../window.mjs";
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
  class TestSpeech {
    get processLocally() { return this.local === true; }
    set processLocally(value) { this.local = value; }
    static async available(options) {
      if (!options.processLocally) throw new Error("The composer requested cloud recognition.");
      return "available";
    }
    static async install() { throw new Error("The installed test recognizer needs no download."); }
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
  await window.evaluate(`document.querySelector(${JSON.stringify(INPUT)}).setSelectionRange(5, 8)`);
  await window.screenshot("01-composer-microphone");
  await begin(window, 1);
  await window.screenshot("02-dictation-listening");
  await window.evaluate('window.testDictationSessions[0].hear("new")');
  await textIs(window, "Keep old tail");
  await window.clickByName("Finish dictation", { role: "button" });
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
