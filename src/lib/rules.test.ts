import { beforeEach, describe, expect, it, vi } from "vitest";
import { userMessage } from "./errors";
import { mockInvoke } from "./mock";
import {
  appliedPartially,
  appliedText,
  buildQuickRule,
  defaultQuickField,
  defaultRuleName,
  describeRule,
  dropIds,
  emptyRule,
  quickAddress,
  quickFields,
  reorderedIds,
  ruleFolderLabel,
  ruleProblem,
  seedFromMessage,
  targetFolders,
} from "./rules";
import type { ApplyRuleResult, Folder, FolderRole, MessagePage, Rule, RuleList } from "./types";

const locale = vi.hoisted(() => ({ value: "en" as "en" | "es-419" }));
vi.mock("#lib/locale.svelte", () => ({
  tr: (en: string, es: string) => (locale.value === "en" ? en : es),
  currentLocale: () => locale.value,
}));

const folder = (path: string, role: FolderRole | null = null, selectable = true): Folder => ({ path, name: path, role, delimiter: "/", selectable });

describe("create rule dialog prefill", () => {
  beforeEach(() => (locale.value = "en"));

  it("prefills the addresses of the right-clicked message and its account", () => {
    const from = [{ name: "Grace", email: "grace@navy.example" }];
    const to = [{ name: null, email: "me@mindy.test" }];
    expect(seedFromMessage({ from, to }, "demo-1")).toEqual({ accountId: "demo-1", from: "grace@navy.example", to: "me@mindy.test" });
    // The seed's account is the row's own, never the open folder's (a combined view has none).
    expect(seedFromMessage({ from }, "demo-2")).toEqual({ accountId: "demo-2", from: "grace@navy.example", to: null });
  });

  it("offers no rule for a message without addresses or account", () => {
    expect(seedFromMessage({ from: [] }, "demo-1")).toBeNull();
    expect(seedFromMessage({ from: [{ name: null, email: " " }], to: [] }, "demo-1")).toBeNull();
    expect(seedFromMessage({ from: [{ name: null, email: "a@b.c" }] }, "")).toBeNull();
  });

  it("starts on the sender ('Remitente'), offers the recipient too, and prefills the matching address", () => {
    const both = { accountId: "a", from: "grace@navy.example", to: "me@mindy.test" };
    expect(defaultQuickField(both)).toBe("fromAddress");
    expect(quickFields(both)).toEqual(["fromAddress", "toAddress"]);
    expect(quickAddress(both, "fromAddress")).toBe("grace@navy.example");
    expect(quickAddress(both, "toAddress")).toBe("me@mindy.test");
    // Only the sides that have an address are offered; without a sender it starts on the recipient.
    const toOnly = { accountId: "a", from: null, to: "me@mindy.test" };
    expect(defaultQuickField(toOnly)).toBe("toAddress");
    expect(quickFields(toOnly)).toEqual(["toAddress"]);
    expect(quickAddress(toOnly, "fromAddress")).toBe("");
    expect(quickFields({ accountId: "a", from: "x@y.z", to: null })).toEqual(["fromAddress"]);
  });

  it("builds 'sender address is <email> → move to folder', with the optional mark as read first", () => {
    const rule = buildQuickRule({ accountId: "a", email: " bob@ex.com ", folder: "Receipts", markRead: false });
    expect(rule).toEqual({
      id: "",
      accountId: "a",
      enabled: true,
      name: "bob@ex.com → Receipts",
      conditions: [{ field: "fromAddress", op: "equals", value: "bob@ex.com" }],
      match: "all",
      actions: [{ type: "move", folder: "Receipts" }],
      stopProcessing: false,
    });
    expect(buildQuickRule({ accountId: "a", email: "bob@ex.com", folder: "Receipts", markRead: true }).actions).toEqual([
      { type: "markRead" },
      { type: "move", folder: "Receipts" },
    ]);
    expect(defaultRuleName("bob@ex.com", "")).toBe("bob@ex.com");
  });

  it("builds a recipient rule when the user picks 'Destinatario'", () => {
    const rule = buildQuickRule({ accountId: "a", email: "me@mindy.test", folder: "Mine", markRead: false, field: "toAddress" });
    expect(rule.conditions).toEqual([{ field: "toAddress", op: "equals", value: "me@mindy.test" }]);
    expect(rule.name).toBe("To: me@mindy.test → Mine");
  });

  it("lists selectable folders except the INBOX as targets", () => {
    const list = [folder("INBOX", "inbox"), folder("Projects", null, false), folder("Projects/Mindy"), folder("Junk", "junk")];
    expect(targetFolders(list).map((f) => f.path)).toEqual(["Projects/Mindy", "Junk"]);
    expect(targetFolders(undefined)).toEqual([]);
  });

  it("localizes special-use folder names and keeps custom ones verbatim", () => {
    const special = [folder("Drafts", "drafts"), folder("Sent", "sent"), folder("Junk", "junk")];
    expect(special.map(ruleFolderLabel)).toEqual(["Drafts", "Sent", "Spam"]);
    expect(ruleFolderLabel(folder("Projects/Mindy"))).toBe("Projects/Mindy");
    locale.value = "es-419";
    expect(special.map(ruleFolderLabel)).toEqual(["Borradores", "Enviados", "Correo no deseado"]);
    expect(ruleFolderLabel(folder("Projects/Mindy"))).toBe("Projects/Mindy");
  });
});

describe("rule editor and list helpers", () => {
  const rules = ["a", "b", "c"].map((id) => ({ id }));
  beforeEach(() => (locale.value = "en"));

  it("validates a rule being edited", () => {
    const ok: Rule = { ...emptyRule("a"), name: "N", conditions: [{ field: "from", op: "contains", value: "x" }], actions: [{ type: "move", folder: "F" }] };
    expect(ruleProblem(ok)).toBeNull();
    // Problems are typed (the backend's own codes) and worded only by errors.ts.
    expect(ruleProblem({ ...ok, name: " " })).toEqual({ kind: "invalid", detail: "rule_name" });
    expect(ruleProblem({ ...ok, conditions: [{ field: "from", op: "contains", value: " " }] })).toEqual({ kind: "invalid", detail: "rule_condition_value" });
    expect(ruleProblem({ ...ok, conditions: [] })).toEqual({ kind: "invalid", detail: "rule_conditions" });
    expect(ruleProblem({ ...ok, actions: [] })).toEqual({ kind: "invalid", detail: "rule_actions" });
    expect(ruleProblem({ ...ok, actions: [{ type: "move", folder: "" }] })).toEqual({ kind: "invalid", detail: "rule_move_folder" });
    locale.value = "es-419";
    expect(userMessage(ruleProblem({ ...ok, name: "" }))).toBe("Ponle un nombre a la regla (hasta 100 caracteres).");
  });

  it("reorders with the arrows and by dropping, refusing impossible moves", () => {
    expect(reorderedIds(rules, 1, -1)).toEqual(["b", "a", "c"]);
    expect(reorderedIds(rules, 1, 1)).toEqual(["a", "c", "b"]);
    expect(reorderedIds(rules, 0, -1)).toBeNull();
    expect(reorderedIds(rules, 2, 1)).toBeNull();
    expect(dropIds(rules, 0, 2)).toEqual(["b", "c", "a"]);
    expect(dropIds(rules, 2, 0)).toEqual(["c", "a", "b"]);
    expect(dropIds(rules, 1, 1)).toBeNull();
  });

  it("describes a rule in both languages", () => {
    const rule: Rule = {
      id: "r",
      accountId: "a",
      enabled: true,
      name: "Bob",
      conditions: [
        { field: "from", op: "equals", value: "bob@ex.com" },
        { field: "subject", op: "contains", value: "invoice" },
      ],
      match: "any",
      actions: [{ type: "markRead" }, { type: "move", folder: "Receipts" }],
      stopProcessing: false,
    };
    expect(describeRule(rule)).toBe("If sender is “bob@ex.com” or subject contains “invoice”: mark as read, move to Receipts");
    locale.value = "es-419";
    expect(describeRule({ ...rule, match: "all" })).toBe("Si remitente es “bob@ex.com” y asunto contiene “invoice”: marcar como leído, mover a Receipts");
    expect(appliedText({ matched: 2, moved: 2 })).toBe("Regla aplicada a 2 mensajes existentes (2 movidos).");
    expect(appliedText({ matched: 1, moved: 1 })).toBe("Regla aplicada a 1 mensaje existente (1 movido).");
    expect(appliedText({ matched: 3, moved: 1 })).toBe("Regla aplicada a 3 mensajes existentes (1 movido).");
    expect(appliedText({ matched: 0, moved: 0 })).toBe("Ningún mensaje existente coincide con esta regla.");
    locale.value = "en";
    expect(appliedText({ matched: 1, moved: 1 })).toBe("Rule applied to 1 existing message (1 moved).");
    expect(describeRule({ ...rule, conditions: [{ field: "toAddress", op: "equals", value: "me@x.com" }] })).toBe(
      "If recipient address is “me@x.com”: mark as read, move to Receipts",
    );
  });

  it("reports a partial run and copied-but-not-removed messages", () => {
    const partial = { matched: 3, moved: 1, markedDeleted: 1, errors: [{ kind: "move" as const, cause: { kind: "refused" as const } }] };
    expect(appliedPartially(partial)).toBe(true);
    expect(appliedPartially({ errors: [] })).toBe(false);
    expect(appliedText(partial)).toBe(
      "Rule applied to 3 existing messages (1 moved). 1 copied but still marked as deleted in the Inbox. Some actions failed: Couldn't move the messages: The server refused the request.",
    );
    expect(appliedText({ matched: 1, moved: 1, markedDeleted: 0, errors: [] })).toBe("Rule applied to 1 existing message (1 moved).");
  });
});

describe("browser preview rules (settings list)", () => {
  const quick = (accountId: string, email: string, folder: string) => buildQuickRule({ accountId, email, folder, markRead: false });

  it("saves, lists per account, toggles, reorders and deletes rules", async () => {
    const one = (await mockInvoke("save_rule", { rule: quick("demo-1", "a@x.com", "Receipts") })) as Rule;
    const two = (await mockInvoke("save_rule", { rule: quick("demo-1", "b@x.com", "Archive") })) as Rule;
    const other = (await mockInvoke("save_rule", { rule: quick("demo-2", "c@x.com", "Archive") })) as Rule;
    expect(one.id).not.toBe("");
    expect(await mockInvoke("list_rules", { accountId: "demo-1" })).toEqual({ rules: [one, two], invalid: [] });
    expect(await mockInvoke("list_rules", { accountId: "demo-2" })).toEqual({ rules: [other], invalid: [] });

    const off = (await mockInvoke("save_rule", { rule: { ...one, enabled: false } })) as Rule;
    expect(off.enabled).toBe(false);
    expect(await mockInvoke("reorder_rules", { accountId: "demo-1", ids: [two.id, one.id] })).toEqual([two, off]);
    expect(((await mockInvoke("list_rules", { accountId: "demo-1" })) as RuleList).rules.map((r) => r.id)).toEqual([two.id, one.id]);

    await mockInvoke("delete_rule", { accountId: "demo-1", id: one.id });
    await mockInvoke("delete_rule", { accountId: "demo-1", id: two.id });
    await mockInvoke("delete_rule", { accountId: "demo-2", id: other.id });
    expect(await mockInvoke("list_rules", { accountId: "demo-1" })).toEqual({ rules: [], invalid: [] });
  });

  it("rejects invalid input and leaves the stored list unchanged", async () => {
    const saved = (await mockInvoke("save_rule", { rule: quick("demo-1", "keep@x.com", "Receipts") })) as Rule;
    const before = await mockInvoke("list_rules", { accountId: "demo-1" });
    await expect(mockInvoke("save_rule", { rule: { ...saved, name: " " } })).rejects.toMatchObject({ kind: "invalid", detail: "rule_name" });
    await expect(mockInvoke("save_rule", { rule: { ...saved, conditions: [] } })).rejects.toMatchObject({ kind: "invalid", detail: "rule_conditions" });
    await expect(mockInvoke("save_rule", { rule: { ...saved, actions: [{ type: "move", folder: " " }] } })).rejects.toMatchObject({ kind: "invalid", detail: "rule_move_folder" });
    await expect(mockInvoke("save_rule", { rule: { ...saved, id: "nope" } })).rejects.toMatchObject({ kind: "invalid", detail: "rule_not_found" });
    await expect(mockInvoke("reorder_rules", { accountId: "demo-1", ids: ["nope"] })).rejects.toMatchObject({ kind: "invalid", detail: "rule_order" });
    await expect(mockInvoke("delete_rule", { accountId: "demo-1", id: "nope" })).rejects.toMatchObject({ kind: "invalid", detail: "rule_not_found" });
    expect(await mockInvoke("list_rules", { accountId: "demo-1" })).toEqual(before);
    await mockInvoke("delete_rule", { accountId: "demo-1", id: saved.id });
  });

  it("applies a rule to the existing INBOX and reports the counts", async () => {
    const inbox = (await mockInvoke("list_messages", { accountId: "demo-1", folder: "INBOX", page: 0, pageSize: 200 })) as MessagePage;
    const sender = inbox.messages[0].from[0].email;
    const expected = inbox.messages.filter((m) => m.from[0]?.email === sender).length;
    const rule = (await mockInvoke("save_rule", { rule: buildQuickRule({ accountId: "demo-1", email: sender, folder: "Receipts", markRead: true }) })) as Rule;
    const result = (await mockInvoke("apply_rule_now", { ruleId: rule.id })) as ApplyRuleResult;
    expect(result).toEqual({ matched: expected, moved: expected, markedDeleted: 0, errors: [] });
    const after = (await mockInvoke("list_messages", { accountId: "demo-1", folder: "INBOX", page: 0, pageSize: 200 })) as MessagePage;
    expect(after.messages.some((m) => m.from[0]?.email === sender)).toBe(false);
    expect(await mockInvoke("apply_rule_now", { ruleId: rule.id })).toEqual({ matched: 0, moved: 0, markedDeleted: 0, errors: [] });
    await mockInvoke("delete_rule", { accountId: "demo-1", id: rule.id });
  });
});
