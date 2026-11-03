// The composer's Access chip shows the icon of the mode the next turn runs in (Ask, Auto review, Full
// access) and no name; its tooltip and accessible name carry it. Full access is tinted as a caution. Home's
// start composer involves no specification, so the chip's menu offers the modes only. The chip stays inside
// the start composer at 1200, 420 and 320 px, in the light and the dark appearance, one screenshot per mode
// and state. Codex's default mode is saved through the core (the Settings pop-up has its own coverage in
// `settings`).
import { StepFailure } from "../window.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import { FIXTURE_PROJECT_NAME, addFixtureProject } from "./fixture-project.mjs";

export const name = "access-chip";
export const description =
  "the Access chip of Home's start composer shows each mode's icon alone (Ask, Auto review, Full access) with its name in the tooltip and for assistive technology, offers only the modes in its menu, tints Full access as a caution and stays inside the composer, light and dark";

const COMPOSER = "main.home .home-start-composer";
const CHIP = `${COMPOSER} .composer-access .composer-chip`;

async function chooseProject(window) {
  await window.waitForSelector("main.home .home-project-button", { timeout: 20_000 });
  const label = await window.evaluate(`document.querySelector(".home-project-button").textContent`);
  if (label === FIXTURE_PROJECT_NAME) return;
  await window.click(".home-project-button");
  await window.clickByName(FIXTURE_PROJECT_NAME, { role: "menuitemradio" });
  await window.waitUntil("the project to be chosen", async () =>
    (await window.evaluate(`document.querySelector(".home-project-button")?.textContent`)) === FIXTURE_PROJECT_NAME,
  );
}

/** The chip's text, icon, accessible name, tooltip, caution mark, colour and whether it lies inside the composer. */
const chipFacts = (window) =>
  window.evaluate(`(() => {
    const chip = document.querySelector(${JSON.stringify(CHIP)});
    const composer = document.querySelector(${JSON.stringify(COMPOSER)});
    if (chip === null || composer === null) return null;
    const box = chip.getBoundingClientRect();
    const frame = composer.getBoundingClientRect();
    return { text: chip.textContent.trim(), boxWidth: Math.round(chip.closest(".composer-box").getBoundingClientRect().width), icons: chip.querySelectorAll("svg").length, label: chip.getAttribute("aria-label"), title: chip.getAttribute("title"), caution: chip.dataset.caution ?? null, color: getComputedStyle(chip).color,
      otherColor: [...composer.querySelectorAll(".composer-chip")].filter((other) => other !== chip).map((other) => getComputedStyle(other).color)[0] ?? null,
      inside: box.left >= frame.left && box.right <= frame.right && box.top >= frame.top && box.bottom <= frame.bottom };
  })()`);

/** The three modes: the core's value, the chip's tooltip and whether it is a caution. */
const LEVELS = [
  { seed: "ask", title: "Ask", caution: false },
  { seed: "auto_review", title: "Auto review", caution: false },
  { seed: "full_access", title: "Full access", caution: true },
];

export async function run(app) {
  await addFixtureProject(app);
  // The start composer's mode is its model's provider's default, so Codex must be the provider.
  await installFakeProvider(app, "A short answer.");
  for (const level of LEVELS) {
    if (level.seed !== "ask") await invoke(app.window, "save_provider_mode", { provider: "codex", mode: level.seed });
    await app.restart();
    const { window } = app;
    await window.waitForSelector("main.home .home-project-button", { timeout: 20_000 });
    await window.waitUntil(`the chip to show ${level.title}`, async () => {
      await chooseProject(window).catch(() => undefined);
      return (await chipFacts(window))?.title === level.title;
    }, { timeout: 60_000 });
    // No specification is involved at Home: the menu offers the modes and no specification changes.
    await window.click(CHIP);
    const groups = await window.evaluate(`[...document.querySelectorAll('[role="menu"] [role="menuitemradio"]')].map((item) => item.textContent.trim())`);
    if (JSON.stringify(groups) !== JSON.stringify(["Ask", "Auto review", "Full access"])) {
      throw new StepFailure(`The Access menu at Home offers ${JSON.stringify(groups)}; expected the three modes only.`);
    }
    await window.press("Escape");
    for (const appearance of ["Light", "Dark"]) {
      await window.setAppearance(appearance);
      for (const width of [1200, 420, 320]) {
        await window.emulateViewport(width);
        await window.waitUntil("the chip to be laid out", async () => (await chipFacts(window))?.inside === true);
        const facts = await chipFacts(window);
        if (facts.text !== "") throw new StepFailure(`The chip shows a name at ${String(width)} px: ${JSON.stringify(facts)}.`);
        if (facts.label !== `Access: ${level.title}`) throw new StepFailure(`The chip's accessible name is ${JSON.stringify(facts.label)}; expected ${JSON.stringify(`Access: ${level.title}`)}.`);
        if (facts.icons < 1) throw new StepFailure(`The chip has no icon: ${JSON.stringify(facts)}.`);
        if ((facts.caution === "true") !== level.caution) throw new StepFailure(`The chip's caution mark is wrong: ${JSON.stringify(facts)}.`);
        if (level.caution && facts.otherColor !== null && facts.color === facts.otherColor) throw new StepFailure(`The Full access chip has the plain chips' colour: ${JSON.stringify(facts)}.`);
        await window.screenshot(`${level.seed}-${appearance.toLowerCase()}-${String(width)}`);
      }
    }
    await window.emulateViewport(null);
    await window.setAppearance("Light");
  }
}
