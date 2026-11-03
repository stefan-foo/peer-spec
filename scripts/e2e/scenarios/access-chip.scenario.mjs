// SPEC-035 D2: the composer's Access chip at Full access, which only Settings > Agent starts a
// discussion with, is tinted as a caution and stays inside the start composer at a narrow width, in
// the light and the dark appearance. The seed is saved through the core (the Settings pop-up has
// its own coverage in `settings`).
import { StepFailure } from "../window.mjs";
import { invoke } from "./fake-provider.mjs";
import { FIXTURE_PROJECT_NAME, addFixtureProject } from "./fixture-project.mjs";

export const name = "access-chip";
export const description =
  "the Access chip of Home's start composer reads Full access with its caution tint and stays inside the composer at 1200 and 420 px, light and dark";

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

/** The chip's text, caution mark, colour and whether it lies inside the composer. */
const chipFacts = (window) =>
  window.evaluate(`(() => {
    const chip = document.querySelector(${JSON.stringify(CHIP)});
    const composer = document.querySelector(${JSON.stringify(COMPOSER)});
    if (chip === null || composer === null) return null;
    const box = chip.getBoundingClientRect();
    const frame = composer.getBoundingClientRect();
    return { text: chip.textContent.trim(), caution: chip.dataset.caution ?? null, color: getComputedStyle(chip).color,
      otherColor: [...composer.querySelectorAll(".composer-chip")].filter((other) => other !== chip).map((other) => getComputedStyle(other).color)[0] ?? null,
      inside: box.left >= frame.left && box.right <= frame.right && box.top >= frame.top && box.bottom <= frame.bottom,
      clipped: chip.scrollWidth > chip.clientWidth + 1 };
  })()`);

export async function run(app) {
  await addFixtureProject(app);
  await app.restart();
  let { window } = app;
  const plain = await window.waitUntil("the start composer's Access chip", async () => {
    await chooseProject(window).catch(() => undefined);
    return chipFacts(window);
  }, { timeout: 60_000 });
  if (plain.text !== "Review changes" || plain.caution !== null) {
    throw new StepFailure(`The chip reads ${JSON.stringify(plain)}; expected Review changes with no caution.`);
  }

  await invoke(window, "save_access_seed", { access: "full_access" });
  await app.restart();
  ({ window } = app);
  await window.waitForSelector("main.home .home-project-button", { timeout: 20_000 });
  await chooseProject(window);
  await window.waitUntil("the chip to read Full access", async () => (await chipFacts(window))?.text === "Full access", { timeout: 30_000 });

  for (const appearance of ["Light", "Dark"]) {
    await window.setAppearance(appearance);
    for (const width of [1200, 420]) {
      await window.emulateViewport(width);
      await window.waitUntil("the chip to be laid out", async () => (await chipFacts(window))?.inside === true);
      const facts = await chipFacts(window);
      if (facts.caution !== "true") throw new StepFailure(`The chip is not marked as a caution: ${JSON.stringify(facts)}.`);
      if (facts.otherColor !== null && facts.color === facts.otherColor) throw new StepFailure(`The Full access chip has the plain chips' colour: ${JSON.stringify(facts)}.`);
      if (facts.clipped) throw new StepFailure(`The chip's text is clipped at ${String(width)} px: ${JSON.stringify(facts)}.`);
      await window.screenshot(`full-access-${appearance.toLowerCase()}-${String(width)}`);
    }
  }
  await window.emulateViewport(null);
  await window.setAppearance("Light");
}
