// The IPC contract, checked from both sides: `commands.ts` is the one list of command names, and this test
// keeps it identical to what the Rust backend registers (names AND argument names, in camelCase as Tauri
// expects), to what `api.ts` calls, and to what the browser-preview mock answers.
import { describe, expect, it, vi } from "vitest";
import apiSource from "./api.ts?raw";
import { API_COMMANDS, SHELL_COMMANDS } from "./commands";
import { BLOCKED_MESSAGES, INVALID_CODES, NETWORK_MESSAGES, NOT_FOUND_MESSAGES, QUALIFIER_MESSAGES, REFUSED_MESSAGES, RULE_PROBLEM_KINDS, RULE_PROBLEMS } from "./errors";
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

/** command → its interface arguments (managed state and handles excluded), with their Rust types. */
function rustSignatures(): Map<string, { name: string; type: string }[]> {
  const found = new Map<string, { name: string; type: string }[]>();
  const pattern = /#\[tauri::command\]\s*(?:pub\s+)?(?:async\s+)?fn\s+(\w+)\s*(?:<[^>]*>)?\s*\(([\s\S]*?)\)\s*(?:->|\{)/g;
  for (const [, name, params] of allRust.matchAll(pattern)) {
    const args = splitTopLevel(params.replace(/\/\/[^\n]*/g, ""))
      .map((p) => {
        const colon = p.indexOf(":");
        return { name: p.slice(0, colon).trim().replace(/^mut\s+/, ""), type: p.slice(colon + 1).trim() };
      })
      .filter((a) => !/^(State<|tauri::State<|AppHandle|tauri::AppHandle|Window|WebviewWindow)/.test(a.type))
      .map((a) => ({ name: camel(a.name), type: a.type }));
    found.set(name, args);
  }
  return found;
}

/** command → the argument names Tauri takes from the interface. */
function rustArguments(): Map<string, string[]> {
  return new Map([...rustSignatures()].map(([name, args]) => [name, args.map((a) => a.name)]));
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

describe("message addressing", () => {
  const signatures = rustSignatures();
  /** What a parameter that addresses a message may be: always a ref (account, folder, UIDVALIDITY, UID), never a bare UID. */
  const ADDRESSING = /^(MessageRef|Vec<MessageRef>|Option<MessageRef>|FolderRef|DraftRef|Option<DraftRef>)$/;
  const addressing = ["message", "messages", "draft", "previous", "folder"];
  /** Parameters named like an address but carrying something else (the composed message, a folder path). */
  const OTHER: Record<string, string> = { send_message: "OutgoingMessage", save_draft: "OutgoingMessage" };

  it("every message or folder argument of a command is a MessageRef, Vec<MessageRef>, DraftRef (a MessageRef) or FolderRef", () => {
    const bad: string[] = [];
    let checked = 0;
    for (const name of API_COMMANDS) {
      for (const arg of signatures.get(name) ?? []) {
        if (!addressing.includes(arg.name)) continue;
        if (arg.name === "folder" && arg.type === "String") continue; // a folder PATH of an account (rename, move, status…), not a message
        if (arg.name === "message" && OTHER[name] === arg.type) continue;
        checked++;
        if (!ADDRESSING.test(arg.type)) bad.push(`${name}(${arg.name}: ${arg.type})`);
      }
    }
    expect(checked).toBeGreaterThan(10);
    expect(bad).toEqual([]);
  });

  it("no command takes a bare uid, uids or uidValidity", () => {
    const bad = API_COMMANDS.flatMap((name) => (signatures.get(name) ?? []).filter((a) => /^(uid|uids|uidValidity)$/.test(a.name)).map((a) => `${name}(${a.name})`));
    expect(bad).toEqual([]);
  });

  it("api.ts types the same arguments as MessageRef values (not numbers or strings)", () => {
    for (const line of apiSource.split(/\r?\n/)) {
      const m = /^\s+(\w+): \((.*?)\) =>/.exec(line);
      if (!m) continue;
      for (const param of splitTopLevel(m[2])) {
        const [pname, ptype] = param.split(":").map((s) => s.trim());
        if (["message", "messages", "draft", "previous"].includes(pname) && !/OutgoingMessage/.test(ptype)) {
          expect(ptype, `${m[1]}(${pname})`).toMatch(/^(MessageRef|MessageRef\[\]|DraftRef( \| null)?)\b/);
        }
      }
    }
  });
});

describe("docs/ARCHITECTURE.md", () => {
  const docs = import.meta.glob("../../docs/ARCHITECTURE.md", { query: "?raw", import: "default", eager: true }) as Record<string, string>;

  it("lists exactly the commands of API_COMMANDS in its command table (one row per command)", () => {
    const text = Object.values(docs)[0] ?? "";
    const listed = [...text.matchAll(/^\|\s*`([a-z_]+)`\s*\|/gm)].map((m) => m[1]);
    expect(new Set(listed).size, "duplicate rows").toBe(listed.length);
    expect([...listed].sort()).toEqual([...API_COMMANDS].sort());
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

/** The string constants of one `pub mod` of error.rs. */
function rustCodes(mod: string): string[] {
  const block = new RegExp(`pub mod ${mod} \\{([\\s\\S]*?)\\n\\}`).exec(rust["../../src-tauri/src/error.rs"])?.[1] ?? "";
  return [...block.matchAll(/pub const \w+: &str = "(\w+)";/g)].map((m) => m[1]);
}

describe("typed error details", () => {
  it("every not_found and cause-qualifier code of the backend is worded", () => {
    expect(Object.keys(NOT_FOUND_MESSAGES).sort()).toEqual(rustCodes("not_found").sort());
    expect(Object.keys(QUALIFIER_MESSAGES).sort()).toEqual(rustCodes("detail").sort());
  });
  it("every network cause and server capability of the backend is worded", () => {
    const errorRs = rust["../../src-tauri/src/error.rs"];
    const causes = [...(/fn code\(self\) -> &'static str \{\s*match self \{\s*NetCause::[\s\S]*?\}\s*\}/.exec(errorRs)?.[0] ?? "").matchAll(/=> "(\w+)"/g)].map((m) => m[1]);
    expect(Object.keys(NETWORK_MESSAGES).sort()).toEqual(causes.filter((c) => c !== "other").sort());
    const capabilities = [...errorRs.matchAll(/Capability::\w+ => "(needs_\w+)"/g)].map((m) => m[1]);
    expect(Object.keys(REFUSED_MESSAGES).sort()).toEqual(capabilities.sort());
  });
  it("words every blocked-attachment reason in both languages", () => {
    expect(Object.keys(BLOCKED_MESSAGES).sort()).toEqual(["antivirus", "dangerous_type", "policy", "undeletable", "unverified", "windows"]);
  });
});

describe("rule problem kinds", () => {
  it("are worded exactly as the variants of ProblemKind in rules.rs (snake_case)", () => {
    const block = /pub enum ProblemKind \{([\s\S]*?)\n\}/.exec(rust["../../src-tauri/src/rules.rs"])?.[1] ?? "";
    const kinds = [...block.replace(/\/\/\/.*$/gm, "").matchAll(/^\s*([A-Z]\w*),?\s*$/gm)].map((m) => m[1].replace(/(?<!^)([A-Z])/g, "_$1").toLowerCase());
    expect(kinds.length).toBeGreaterThan(0);
    expect([...RULE_PROBLEM_KINDS].sort()).toEqual(kinds.sort());
    expect(Object.keys(RULE_PROBLEMS).sort()).toEqual(kinds.filter((k) => k !== "invalid").sort());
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
