import { describe, expect, it } from "vitest";
import { filterCommands, movePaletteIndex, scoreCommand, type PaletteCommand } from "./command-palette";

const noop = () => {};

function cmd(id: string, title: string, extra: Partial<PaletteCommand> = {}): PaletteCommand {
  return { id, title, category: "actions", run: noop, ...extra };
}

describe("command-palette fuzzy ranking", () => {
  const sample: PaletteCommand[] = [
    cmd("compose", "New message", { keywords: ["compose", "write"] }),
    cmd("settings", "Open settings", { keywords: ["preferences"] }),
    cmd("theme", "Switch to dark theme", { category: "appearance", subtitle: "Toggle light / dark theme" }),
    cmd("inbox-work", "Go to Inbox", { category: "navigation", subtitle: "Work", keywords: ["work@example.com"] }),
    cmd("archive-work", "Go to Archive", { category: "navigation", subtitle: "Work" }),
    cmd("move-archive", "Move 2 messages to Archive", { category: "move", subtitle: "Work" }),
    cmd("spanish", "Configuración rápida", { keywords: ["ajustes"] }),
  ];

  it("returns all commands in original order when query is empty or whitespace", () => {
    expect(filterCommands(sample, "").map((c) => c.id)).toEqual(sample.map((c) => c.id));
    expect(filterCommands(sample, "   ").map((c) => c.id)).toEqual(sample.map((c) => c.id));
  });

  it("ranks exact and prefix title matches above substring and subsequence matches", () => {
    const items = [
      cmd("subseq", "A real chat hive"),
      cmd("substr", "Open archive"),
      cmd("prefix", "Archive folder"),
      cmd("exact", "Archive"),
    ];
    expect(filterCommands(items, "archive").map((c) => c.id)).toEqual(["exact", "prefix", "substr", "subseq"]);
  });

  it("supports fuzzy subsequence matching across words", () => {
    const ranked = filterCommands(sample, "nmsg");
    expect(ranked[0]?.id).toBe("compose");
  });

  it("matches across title, subtitle, and keywords for multi-token queries", () => {
    const ranked = filterCommands(sample, "move work");
    expect(ranked.map((c) => c.id)).toEqual(["move-archive"]);

    const byEmail = filterCommands(sample, "inbox work@example.com");
    expect(byEmail.map((c) => c.id)).toEqual(["inbox-work"]);
  });

  it("matches case-insensitively and ignores diacritics", () => {
    expect(filterCommands(sample, "configuracion").map((c) => c.id)).toEqual(["spanish"]);
    expect(filterCommands(sample, "RAPIDA").map((c) => c.id)).toEqual(["spanish"]);
  });

  it("returns empty array when no command matches", () => {
    expect(filterCommands(sample, "zzzznotfound")).toEqual([]);
    expect(scoreCommand(sample[0], "zzzz")).toBeNull();
  });

  it("weights title matches above subtitle-only matches", () => {
    const titleScore = scoreCommand(cmd("a", "Archive"), "archive")!;
    const subtitleScore = scoreCommand(cmd("b", "Other", { subtitle: "Archive" }), "archive")!;
    expect(titleScore).toBeGreaterThan(subtitleScore);
  });
});

describe("movePaletteIndex", () => {
  it("returns -1 for empty lists", () => {
    expect(movePaletteIndex(0, 1, 0)).toBe(-1);
    expect(movePaletteIndex(-1, -1, 0)).toBe(-1);
  });

  it("wraps around in both directions", () => {
    expect(movePaletteIndex(0, 1, 3)).toBe(1);
    expect(movePaletteIndex(2, 1, 3)).toBe(0);
    expect(movePaletteIndex(0, -1, 3)).toBe(2);
    expect(movePaletteIndex(-1, 1, 3)).toBe(0);
    expect(movePaletteIndex(-1, -1, 3)).toBe(2);
  });
});
