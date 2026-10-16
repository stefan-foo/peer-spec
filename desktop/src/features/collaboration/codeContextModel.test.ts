import { describe, expect, it } from "vitest";

import type { CheckoutMissing, CodeContextStatus, LocalCode, PersonContext } from "../../generated/bindings";
import { avatarTooltip } from "./collaborationModel";
import { checkoutLabel, codeNote, codeSummary, divergenceText, personFor } from "./codeContextModel";

function person(overrides: Partial<PersonContext>): PersonContext {
  return {
    person: "Ana",
    pin: "a".repeat(64),
    is_self: false,
    is_host: false,
    branch: "main",
    head_short: "abc1234",
    head: "abc1234".padEnd(40, "0"),
    outside_spec_changes: false,
    state: "Matches",
    distance: null,
    commit: "Present",
    remote_branch: "Pushed",
    ...overrides,
  };
}

function status(people: PersonContext[], aligned: boolean): CodeContextStatus {
  const you = people.find((entry) => entry.is_self);
  if (you === undefined) throw new Error("a status names its own person");
  return {
    you,
    people,
    aligned,
    local: { checkout: { Missing: { reason: "NotRead" } }, worktrees: [], has_remote: false, candidates: [] },
  };
}

describe("code context wording", () => {
  it("names the host's checkout and yours when your commit differs", () => {
    const host = person({ is_host: true, branch: "feature/x" });
    const you = person({
      person: "",
      is_self: true,
      head_short: "def5678",
      state: "DifferentCommit",
    });
    expect(divergenceText(status([host, you], false))).toBe(
      "Different workspaces: Ana is on feature/x @abc1234 · you are on main @def5678",
    );
  });

  it("names whoever differs from the host, then you", () => {
    const host = person({ person: "Alex", is_host: true, is_self: true });
    const bo = person({ person: "Bo", outside_spec_changes: true, state: "UncommittedCode" });
    const cy = person({ person: "Cy", branch: null, head_short: "0123456", state: "DifferentCommit" });
    expect(divergenceText(status([host, bo, cy], false))).toBe(
      "Different workspaces: Bo is on main @abc1234 with uncommitted workspace changes · Cy is on a detached HEAD @0123456 · you are on main @abc1234",
    );
  });

  it("says nothing while everyone's code matches", () => {
    const host = person({ is_host: true });
    const you = person({ person: "", is_self: true, state: "NoCodeContext", head_short: null, branch: null });
    expect(divergenceText(status([host, you], true))).toBeNull();
  });

  it("adds the checkout to the avatar tooltip", () => {
    const ana = person({ outside_spec_changes: true });
    expect(codeNote(ana)).toBe("main @abc1234 · uncommitted workspace changes");
    expect(codeNote(person({ head_short: null, branch: null }))).toBeNull();
    const context = status([ana, person({ person: "", pin: null, is_self: true })], true);
    const avatar = {
      key: "a",
      pin: "a".repeat(64),
      name: "Ana",
      color: 0,
      isSelf: false,
      connected: true,
      openFile: "design.md",
    };
    const found = personFor(context, avatar);
    expect(found).toBe(ana);
    expect(avatarTooltip({ ...avatar, code: codeNote(ana) })).toBe(
      "Ana · viewing design.md · main @abc1234 · uncommitted workspace changes",
    );
    expect(personFor(context, { pin: null, isSelf: true })?.is_self).toBe(true);
    expect(personFor(null, avatar)).toBeNull();
  });

  it("summarises a row's checkout without the commit hash", () => {
    expect(codeSummary(person({ is_host: true }))).toBe("main");
    expect(codeSummary(person({}))).toBe("main · same as host");
    expect(codeSummary(person({ state: "DifferentCommit", branch: null }))).toBe(
      "a detached HEAD · different commit",
    );
    expect(codeSummary(person({ state: "UncommittedCode", outside_spec_changes: true }))).toBe(
      "main · uncommitted workspace changes",
    );
    expect(codeSummary(person({ head_short: null, branch: null, state: "NoCodeContext" }))).toBeNull();
  });

  it("says how many commits a different commit is ahead or behind when the core counted it", () => {
    const different = (ahead: number, behind: number) =>
      codeSummary(person({ state: "DifferentCommit", distance: { ahead, behind } }));
    expect(different(2, 0)).toBe("main · 2 commits ahead");
    expect(different(1, 0)).toBe("main · 1 commit ahead");
    expect(different(0, 1)).toBe("main · 1 commit behind");
    expect(different(0, 3)).toBe("main · 3 commits behind");
    expect(different(2, 1)).toBe("main · 2 ahead, 1 behind");
    // Not counted (a commit this repository does not hold, unrelated histories): unchanged wording.
    expect(codeSummary(person({ state: "DifferentCommit", distance: null }))).toBe("main · different commit");
    // The commit hash stays in the tooltip.
    expect(codeNote(person({ state: "DifferentCommit", distance: { ahead: 2, behind: 0 } }))).toBe(
      "main @abc1234",
    );
  });

  it("gives two people with the same name each their own checkout", () => {
    const first = person({ pin: "1".repeat(64), branch: "main" });
    const second = person({ pin: "2".repeat(64), branch: "feature/x", head_short: "def5678" });
    const context = status([first, second, person({ person: "", pin: null, is_self: true })], true);
    expect(personFor(context, { pin: "2".repeat(64), isSelf: false })).toBe(second);
    expect(personFor(context, { pin: "1".repeat(64), isSelf: false })).toBe(first);
    // A person whose device is not recorded matches nobody rather than a namesake.
    expect(personFor(context, { pin: null, isSelf: false })).toBeNull();
  });

  it("labels the joined specification's checkout in the sidebar", () => {
    const ready: LocalCode = {
      checkout: {
        Ready: {
          project_id: "p",
          project_label: "Repo",
          root: "C:/work/repo",
          agent_running: false,
        },
      },
      worktrees: [],
      has_remote: false,
      candidates: [],
    };
    const missing = (reason: CheckoutMissing): LocalCode => ({ ...ready, checkout: { Missing: { reason } } });
    expect(checkoutLabel(null, null)).toBe("Checking checkout…");
    expect(checkoutLabel(ready, null)).toBe("Repo");
    expect(checkoutLabel(ready, person({ branch: "dev" }))).toBe("dev");
    expect(checkoutLabel(ready, person({ branch: null }))).toBe("Detached · abc1234");
    expect(checkoutLabel(missing("NoMatchingProject"), null)).toBe("No checkout");
    expect(checkoutLabel(missing("SeveralCheckouts"), null)).toBe("Choose checkout");
    expect(checkoutLabel(missing("CheckoutClosed"), null)).toBe("No checkout");
    expect(checkoutLabel(missing({ Untrusted: { project_id: "p", project_label: "Repo" } }), null)).toBe(
      "Checkout not trusted",
    );
  });
});
