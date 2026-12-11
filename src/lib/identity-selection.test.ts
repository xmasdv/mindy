import { describe, expect, it, vi } from "vitest";
import { IdentitySelection } from "./identity-selection";
vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));
import type { Identity } from "./types";

const identity = (id: string): Identity => ({ id, displayName: id, email: `${id}@example.test`, replyTo: null });
function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((r) => { resolve = r; });
  return { promise, resolve };
}

describe("identity selection", () => {
  it("defaults to account sender, resets on account switch and ignores stale responses", async () => {
    const first = deferred<Identity[]>();
    const second = deferred<Identity[]>();
    const snapshots: string[] = [];
    const selection = new IdentitySelection((id) => id === "a" ? first.promise : second.promise,
      (state) => snapshots.push(`${state.accountId}:${state.selectedId}:${state.identities.map((i) => i.id)}`));
    const a = selection.switchAccount("a");
    const b = selection.switchAccount("b");
    second.resolve([identity("b-alias")]);
    await b;
    selection.select("b-alias");
    first.resolve([identity("a-alias")]);
    await a;
    expect(selection.state.accountId).toBe("b");
    expect(selection.state.selectedId).toBe("b-alias");
    expect(selection.state.identities.map((i) => i.id)).toEqual(["b-alias"]);
    expect(snapshots).not.toContain("b::a-alias");
    await selection.switchAccount("a");
    expect(selection.state.selectedId).toBe("");
    expect(selection.state.identities.map((i) => i.id)).toEqual(["a-alias"]);
  });

  it("rejects foreign selections and surfaces current load failures without retaining old identities", async () => {
    const selection = new IdentitySelection(async (id) => {
      if (id === "bad") throw Object.assign(new Error("offline"), { kind: "network" });
      return [identity("one")];
    }, () => {});
    await selection.switchAccount("a");
    selection.select("one");
    selection.select("foreign");
    expect(selection.state.selectedId).toBe("");
    await selection.switchAccount("bad");
    expect(selection.state.identities).toEqual([]);
    expect(selection.state.selectedId).toBe("");
    expect(selection.state.error).toBe("Could not reach the server. Check your connection.");
  });
});
