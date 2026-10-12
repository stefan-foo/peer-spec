import { describe, expect, it } from "vitest";

import { type AppCommand, appCommandLabels, commandShortcutLabel } from "../../app/appCommands";
import type { CatalogPresentation, DiscussionSummary } from "../../generated/bindings";
import {
  type PaletteEntry,
  commandEntries,
  discussionEntries,
  flattenSections,
  paletteCommands,
  rankPalette,
  specificationEntries,
} from "./paletteModel";

function command(id: AppCommand, label: string, shortcut = ""): PaletteEntry {
  return {
    id: `command:${id}`,
    group: "commands",
    label,
    shortcut,
    action: { kind: "command", command: id },
  };
}

function specification(id: string, title: string, project: string): PaletteEntry {
  return {
    id: `specification:${id}`,
    group: "specifications",
    label: title,
    detail: project,
    action: { kind: "specification", specificationId: id },
  };
}

function ids(entries: readonly PaletteEntry[]): string[] {
  return entries.map((entry) => entry.id);
}

function rankedIds(entries: readonly PaletteEntry[], query: string): string[] {
  return ids(flattenSections(rankPalette(entries, query)));
}

describe("ranking", () => {
  const entries = [
    command("show_activity", "Show activity", "Ctrl+Shift+A"),
    command("toggle_sidebar", "Show or hide sidebar", "Ctrl+B"),
    command("read_mode", "Read", "Ctrl+1"),
    specification("a", "Reading list", "Notes"),
    specification("b", "Sidebar redesign", "Peer Spec"),
    specification("c", "Archive of old drafts", "Peer Spec"),
  ];

  it("ranks an exact label above a prefix above a later word above a substring", () => {
    expect(rankedIds(entries, "read")).toEqual(["command:read_mode", "specification:a"]);
    expect(
      rankedIds(
        [command("quit", "Unread"), command("zoom_in", "Spread out"), command("zoom_out", "Read")],
        "read",
      ),
    ).toEqual(["command:zoom_out", "command:quit", "command:zoom_in"]);
    expect(
      rankedIds(
        [command("zoom_in", "Do not read this"), command("zoom_out", "Reader"), command("quit", "Misread")],
        "read",
      ),
    ).toEqual(["command:zoom_out", "command:zoom_in", "command:quit"]);
  });

  it("finds letters typed in order and rejects letters spread too far", () => {
    expect(rankedIds(entries, "sdbr")).toEqual(["specification:b"]);
    expect(rankedIds(entries, "zq")).toEqual([]);
    // "a", "t" and "s" occur in "Archive of old drafts", but too far apart.
    expect(rankedIds(entries, "ats")).toEqual([]);
  });

  it("needs every typed word and matches the detail with less weight than the label", () => {
    expect(rankedIds(entries, "peer side")).toEqual(["specification:b"]);
    expect(rankedIds(entries, "notes list")).toEqual(["specification:a"]);
    const byDetail = [specification("x", "Plan", "Sidebar"), specification("y", "Sidebar plan", "Other")];
    expect(rankedIds(byDetail, "sidebar")).toEqual(["specification:y", "specification:x"]);
  });

  it("ignores case and accents", () => {
    expect(rankedIds([specification("r", "Résumé review", "Home")], "RESUME")).toEqual(["specification:r"]);
  });

  it("keeps the given order for equal matches and puts the shorter label first", () => {
    const tie = [
      command("zoom_in", "Zoom in"),
      command("zoom_out", "Zoom out"),
      command("zoom_actual", "Zoom"),
    ];
    expect(rankedIds(tie, "zoom")).toEqual(["command:zoom_actual", "command:zoom_in", "command:zoom_out"]);
  });

  it("lists the group holding the best match first", () => {
    const sections = rankPalette(entries, "sidebar");
    expect(sections.map((section) => section.group)).toEqual(["specifications", "commands"]);
    expect(sections.map((section) => section.heading)).toEqual(["Specifications", "Commands"]);
  });
});

describe("application keymap", () => {
  it("shows the Agent work and edit history accelerators from the shared commands", () => {
    const entries = commandEntries(
      () => true,
      (id) => appCommandLabels[id],
      commandShortcutLabel,
    );
    expect(entries.find((entry) => entry.id === "command:show_notifications")).toMatchObject({
      label: "Agent work",
      shortcut: "Ctrl+Shift+A",
    });
    expect(entries.find((entry) => entry.id === "command:show_activity")).toMatchObject({
      label: "Show edit history",
      shortcut: "Ctrl+Shift+N",
    });
  });
});

describe("a blank query", () => {
  it("lists the entries as given in fixed group order, a few per group", () => {
    const many = Array.from({ length: 9 }, (_, index) =>
      specification(String(index), `Specification ${String(index)}`, "Project"),
    );
    const sections = rankPalette([...many, command("read_mode", "Read")], "  ");
    expect(sections.map((section) => section.group)).toEqual(["commands", "specifications"]);
    expect(sections[1]?.entries).toHaveLength(6);
    expect(ids(sections[1]?.entries ?? [])).toEqual(ids(many.slice(0, 6)));
  });

  it("limits the results of a query per group", () => {
    const many = Array.from({ length: 12 }, (_, index) =>
      specification(String(index), `Plan ${String(index)}`, "Project"),
    );
    expect(rankPalette(many, "plan")[0]?.entries).toHaveLength(8);
  });
});

describe("sources", () => {
  it("offers only the available commands, in the palette's order, with their shortcuts", () => {
    const entries = commandEntries(
      (candidate) => candidate === "open_settings" || candidate === "add_specification",
      (candidate) => candidate.toUpperCase(),
      () => "Ctrl+X",
    );
    expect(ids(entries)).toEqual(["command:add_specification", "command:open_settings"]);
    expect(entries[0]).toMatchObject({ label: "ADD_SPECIFICATION", shortcut: "Ctrl+X" });
  });

  it("never offers quit or the palette itself", () => {
    expect(paletteCommands).not.toContain("quit");
    expect(paletteCommands).not.toContain("open_palette");
  });

  it("names the project of a specification and marks unavailable and opened ones", () => {
    const row = { available: true, project_id: null, relative_path: "", path: "" };
    const presentation = {
      projects: [
        {
          label: "Peer Spec",
          specifications: [
            { ...row, id: "s1", title: "Editing" },
            { ...row, id: "s2", title: "Gone", available: false },
          ],
        },
      ],
      standalone_specs: [{ ...row, id: "s3", title: "Loose" }],
    } as unknown as CatalogPresentation;
    expect(specificationEntries(presentation).map((entry) => [entry.label, entry.detail])).toEqual([
      ["Editing", "Peer Spec"],
      ["Gone", "Peer Spec · Unavailable"],
      ["Loose", "Opened specification"],
    ]);
    expect(specificationEntries(null)).toEqual([]);
  });

  it("titles an untitled discussion and marks a resolved one", () => {
    const summaries = [
      { id: "d1", title: "  ", resolved: false },
      { id: "d2", title: "Scope", resolved: true },
    ] as unknown as DiscussionSummary[];
    expect(discussionEntries(summaries).map((entry) => [entry.label, entry.detail])).toEqual([
      ["Untitled discussion", undefined],
      ["Scope", "Resolved"],
    ]);
  });
});
