// SPEC-035 D2: the composer's Access chip shows its level's own icon with a short name ("Review", "Auto",
// "Full access") and the icon alone when the composer box is narrow; its accessible name keeps the full
// level. Full access, which only Settings > Agent starts a discussion with, is tinted as a caution. The
// chip stays inside the start composer at 1200 and 420 px, in the light and the dark appearance, one
// screenshot per level and state. The seed is saved through the core (the Settings pop-up has its own
// coverage in `settings`).
import { StepFailure } from "../window.mjs";
import { invoke } from "./fake-provider.mjs";
import { FIXTURE_PROJECT_NAME, addFixtureProject } from "./fixture-project.mjs";

export const name = "access-chip";
export const description =
  "the Access chip of Home's start composer shows each level's icon with its short name (Review, Auto, Full access) and the icon alone at 420 px, keeps the full name for assistive technology, tints Full access as a caution and stays inside the composer, light and dark";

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

/** The chip's text, icon, accessible name, caution mark, colour and whether it lies inside the composer. */
const chipFacts = (window) =>
  window.evaluate(`(() => {
    const chip = document.querySelector(${JSON.stringify(CHIP)});
    const composer = document.querySelector(${JSON.stringify(COMPOSER)});
    if (chip === null || composer === null) return null;
    const box = chip.getBoundingClientRect();
    const frame = composer.getBoundingClientRect();
    return { text: chip.textContent.trim(), boxWidth: Math.round(chip.closest(".composer-box").getBoundingClientRect().width), icons: chip.querySelectorAll("svg").length, label: chip.getAttribute("aria-label"), caution: chip.dataset.caution ?? null, color: getComputedStyle(chip).color,
      otherColor: [...composer.querySelectorAll(".composer-chip")].filter((other) => other !== chip).map((other) => getComputedStyle(other).color)[0] ?? null,
      inside: box.left >= frame.left && box.right <= frame.right && box.top >= frame.top && box.bottom <= frame.bottom,
      clipped: chip.scrollWidth > chip.clientWidth + 1 };
  })()`);

/** The three levels: the core's seed value, the chip's short name, its full name and whether it is a caution. */
const LEVELS = [
  { seed: "review_changes", text: "Review", label: "Access: Review changes", caution: false },
  { seed: "edit_automatically", text: "Auto", label: "Access: Edit automatically", caution: false },
  { seed: "full_access", text: "Full access", label: "Access: Full access", caution: true },
];

export async function run(app) {
  await addFixtureProject(app);
  for (const level of LEVELS) {
    if (level.seed !== "review_changes") await invoke(app.window, "save_access_seed", { access: level.seed });
    await app.restart();
    const { window } = app;
    await window.waitForSelector("main.home .home-project-button", { timeout: 20_000 });
    await window.waitUntil(`the chip to read ${level.text}`, async () => {
      await chooseProject(window).catch(() => undefined);
      return (await chipFacts(window))?.text === level.text;
    }, { timeout: 60_000 });
    for (const appearance of ["Light", "Dark"]) {
      await window.setAppearance(appearance);
      for (const width of [1200, 420, 320]) {
        await window.emulateViewport(width);
        await window.waitUntil("the chip to be laid out", async () => (await chipFacts(window))?.inside === true);
        // The icon alone when the composer box is narrower than 300 px (the measure runs on resize), name and icon otherwise.
        await window.waitUntil("the chip to follow the composer's width", async () => {
          const shown = await chipFacts(window);
          return shown.text === (shown.boxWidth < 300 ? "" : level.text);
        }).catch(async (error) => {
          throw new StepFailure(`${error.message} (${level.seed} at ${String(width)} px: ${JSON.stringify(await chipFacts(window))})`);
        });
        if (width === 320 && (await chipFacts(window)).text !== "") throw new StepFailure("The chip still shows its name at 320 px.");
        const facts = await chipFacts(window);
        if (facts.label !== level.label) throw new StepFailure(`The chip's accessible name is ${JSON.stringify(facts.label)}; expected ${JSON.stringify(level.label)}.`);
        if (facts.icons < 1) throw new StepFailure(`The chip has no icon: ${JSON.stringify(facts)}.`);
        if ((facts.caution === "true") !== level.caution) throw new StepFailure(`The chip's caution mark is wrong: ${JSON.stringify(facts)}.`);
        if (level.caution && facts.otherColor !== null && facts.color === facts.otherColor) throw new StepFailure(`The Full access chip has the plain chips' colour: ${JSON.stringify(facts)}.`);
        if (facts.clipped) throw new StepFailure(`The chip's text is clipped at ${String(width)} px: ${JSON.stringify(facts)}.`);
        await window.screenshot(`${level.seed}-${appearance.toLowerCase()}-${String(width)}`);
      }
    }
    await window.emulateViewport(null);
    await window.setAppearance("Light");
  }
}
