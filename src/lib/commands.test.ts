// The IPC contract, checked from both sides: `commands.ts` is the one list of command names, and this test
// keeps it identical to what the Rust backend registers (names AND argument names, in camelCase as Tauri
// expects), to what `api.ts` calls, and to what the browser-preview mock answers.
import { describe, expect, it, vi } from "vitest";
import apiSource from "./api.ts?raw";
import { API_COMMANDS, SHELL_COMMANDS } from "./commands";
import { INVALID_CODES } from "./errors";
import { mockInvoke } from "./mock";

const rust = import.meta.glob("../../src-tauri/src/**/*.rs", { query: "?raw", import: "default", eager: true }) as Record<string, string>;
const frontend = import.meta.glob(["./**/*.ts", "./**/*.svelte", "!./**/*.test.ts"], { query: "?raw", import: "default", eager: true }) as Record<string, string>;
const allRust = Object.values(rust).join("\n");

/** Splits on commas that are not inside <>, () or []. */
function splitTopLevel(text: string): string[] {
  const parts: string[] = [];
  let depth = 0;
  let current = "";
  for (const ch of text) {
    if (ch === "<" || ch === "(" || ch === "[" || ch === "{") depth++;
    if (ch === ">" || ch === ")" || ch === "]" || ch === "}") depth--;
    if (ch === "," && depth === 0) {
      parts.push(current);
      current = "";
    } else current += ch;
  }
  if (current.trim()) parts.push(current);
  return parts.map((p) => p.trim()).filter(Boolean);
}

const camel = (snake: string) => snake.replace(/_([a-z])/g, (_, c: string) => c.toUpperCase());

/** command → the argument names Tauri takes from the interface (managed state and handles excluded). */
function rustArguments(): Map<string, string[]> {
  const found = new Map<string, string[]>();
  const pattern = /#\[tauri::command\]\s*(?:pub\s+)?(?:async\s+)?fn\s+(\w+)\s*(?:<[^>]*>)?\s*\(([\s\S]*?)\)\s*(?:->|\{)/g;
  for (const [, name, params] of allRust.matchAll(pattern)) {
    const args = splitTopLevel(params.replace(/\/\/[^\n]*/g, ""))
      .map((p) => {
        const colon = p.indexOf(":");
        return { name: p.slice(0, colon).trim().replace(/^mut\s+/, ""), type: p.slice(colon + 1).trim() };
      })
      .filter((a) => !/^(State<|tauri::State<|AppHandle|tauri::AppHandle|Window|WebviewWindow)/.test(a.type))
      .map((a) => camel(a.name));
    found.set(name, args);
  }
  return found;
}

function registeredCommands(): string[] {
  const body = /generate_handler!\[([\s\S]*?)\]/.exec(rust["../../src-tauri/src/lib.rs"])?.[1] ?? "";
  return splitTopLevel(body).map((entry) => entry.split("::").pop()!.trim());
}

/** command → the argument keys `api.ts` sends. */
function apiArguments(): Map<string, string[]> {
  const found = new Map<string, string[]>();
  for (const [, name, args] of apiSource.matchAll(/call<[^(]*>\(\s*"(\w+)"(?:,\s*\{([^}]*)\})?\s*\)/g)) {
    found.set(name, splitTopLevel(args ?? "").map((entry) => (entry.includes(":") ? entry.slice(0, entry.indexOf(":")) : entry).trim()));
  }
  return found;
}

describe("the command list", () => {
  it("is exactly what the backend registers", () => {
    expect([...API_COMMANDS, ...SHELL_COMMANDS].sort()).toEqual(registeredCommands().sort());
  });

  it("has every api.ts call in it and every API command called by api.ts", () => {
    expect([...apiArguments().keys()].sort()).toEqual([...API_COMMANDS].sort());
  });

  it("covers every direct invoke() of the interface (language, updater) and nothing else", () => {
    const direct = new Set<string>();
    for (const source of Object.values(frontend)) for (const [, name] of source.matchAll(/\binvoke(?:<[^(]*>)?\(\s*"(\w+)"/g)) direct.add(name);
    expect([...direct].sort()).toEqual([...SHELL_COMMANDS].sort());
  });
});

describe("argument names", () => {
  const backend = rustArguments();
  const api = apiArguments();

  it("find every registered command in the Rust sources", () => {
    for (const name of registeredCommands()) expect(backend.has(name), name).toBe(true);
  });

  it("are the same in api.ts and in the Rust signature of every command", () => {
    for (const name of API_COMMANDS) {
      expect([...(api.get(name) ?? [])].sort(), name).toEqual([...(backend.get(name) ?? [])].sort());
    }
  });
});

describe("the browser-preview mock", () => {
  it("answers every api command (an unknown command is the only thing it refuses by name)", async () => {
    vi.useFakeTimers();
    try {
      for (const name of API_COMMANDS) {
        const run = mockInvoke(name, {}).then(() => null, (error: unknown) => error);
        await vi.runAllTimersAsync();
        expect(await run, name).not.toBe(`Unknown command: ${name}`);
      }
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("invalid detail codes", () => {
  it("are worded in the interface exactly as the backend lists them", () => {
    const errorRs = rust["../../src-tauri/src/error.rs"];
    const block = /pub mod invalid \{([\s\S]*?)\n\}/.exec(errorRs)?.[1] ?? "";
    const codes = [...block.matchAll(/pub const \w+: &str = "(\w+)";/g)].map((m) => m[1]);
    expect(codes.length).toBeGreaterThan(0);
    expect([...INVALID_CODES].sort()).toEqual(codes.sort());
  });
});
