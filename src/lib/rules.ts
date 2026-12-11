// Pure helpers for mail rules: the quick "create rule" dialog, the settings editor and the list.
import { folderLabel } from "./format";
import { tr } from "./locale.svelte";
import { problemMessage, type ErrorReason } from "./errors";
import type { Address, ApplyRuleResult, Folder, Rule, RuleAction, RuleCondition, RuleField } from "./types";

export const MAX_RULE_ITEMS = 10;

/** What the quick dialog can match: the sender's or the recipient's mailbox address (exact). */
export type QuickField = "fromAddress" | "toAddress";

/** What a right-click on a message passes to the dialog. */
export interface RuleSeed {
  accountId: string;
  /** The first sender's address, or null. */
  from: string | null;
  /** The first recipient's address, or null. */
  to: string | null;
}

/** The first address of a list, or null when there is none. */
export function firstAddress(list: Address[] | undefined): string | null {
  const email = list?.[0]?.email?.trim();
  return email ? email : null;
}

/** Seed for "Create rule…" on a message: the message's own account (its ref's) and its addresses. */
export function seedFromMessage(message: { from: Address[]; to?: Address[] }, accountId: string): RuleSeed | null {
  const from = firstAddress(message.from);
  const to = firstAddress(message.to);
  return (from || to) && accountId ? { accountId, from, to } : null;
}

/** The field the dialog starts with: the sender ("Remitente"), or the recipient when there is no sender. */
export function defaultQuickField(seed: RuleSeed): QuickField {
  return seed.from || !seed.to ? "fromAddress" : "toAddress";
}

/** The address a quick rule on `field` matches (prefilled in the dialog). */
export function quickAddress(seed: RuleSeed, field: QuickField): string {
  return (field === "fromAddress" ? seed.from : seed.to) ?? "";
}

/** The fields the dialog offers for a message: only the ones it has an address for, sender first. */
export function quickFields(seed: RuleSeed): QuickField[] {
  return (["fromAddress", "toAddress"] as const).filter((f) => quickAddress(seed, f));
}

/** Default rule name; independent of the language so it stays meaningful when it is listed later. */
export function defaultRuleName(email: string, folder: string, field: QuickField = "fromAddress"): string {
  const who = field === "toAddress" ? `To: ${email}` : email;
  return folder ? `${who} → ${folder}` : who;
}

export interface QuickRuleInput {
  accountId: string;
  email: string;
  folder: string;
  markRead: boolean;
  /** Which address to match; the sender by default. */
  field?: QuickField;
}

/** The rule saved by the quick dialog: sender (or recipient) address equals the address → (mark read, then) move. */
export function buildQuickRule(input: QuickRuleInput): Rule {
  const field = input.field ?? "fromAddress";
  const actions: RuleAction[] = [];
  if (input.markRead) actions.push({ type: "markRead" });
  actions.push({ type: "move", folder: input.folder });
  return {
    id: "",
    accountId: input.accountId,
    enabled: true,
    name: defaultRuleName(input.email.trim(), input.folder, field),
    conditions: [{ field, op: "equals", value: input.email.trim() }],
    match: "all",
    actions,
    stopProcessing: false,
  };
}

/** Folders a rule can move to: selectable ones, except the INBOX itself. */
export function targetFolders(folders: Folder[] | undefined): Folder[] {
  return (folders ?? []).filter((f) => f.selectable && f.role !== "inbox");
}

/** Folder name in rule pickers: localized for special-use folders, custom paths verbatim. */
export function ruleFolderLabel(f: Folder): string {
  return f.role ? folderLabel(f) : f.path;
}

export function emptyRule(accountId: string): Rule {
  return {
    id: "",
    accountId,
    enabled: true,
    name: "",
    conditions: [{ field: "from", op: "contains", value: "" }],
    match: "all",
    actions: [{ type: "move", folder: "" }],
    stopProcessing: false,
  };
}

const invalid = (detail: string): ErrorReason => ({ kind: "invalid", detail });

/** The first thing wrong with a rule being edited (the same codes the backend refuses with), or null. Worded by `errors.ts`. */
export function ruleProblem(rule: Rule): ErrorReason | null {
  if (!rule.name.trim()) return invalid("rule_name");
  if (!rule.conditions.length) return invalid("rule_conditions");
  if (rule.conditions.some((c) => !c.value.trim())) return invalid("rule_condition_value");
  if (!rule.actions.length) return invalid("rule_actions");
  if (rule.actions.some((a) => a.type === "move" && !a.folder.trim())) return invalid("rule_move_folder");
  return null;
}

/** New running order after moving the rule at `index` by `delta`; null when it cannot move. */
export function reorderedIds(rules: Pick<Rule, "id">[], index: number, delta: -1 | 1): string[] | null {
  const to = index + delta;
  if (index < 0 || index >= rules.length || to < 0 || to >= rules.length) return null;
  const ids = rules.map((r) => r.id);
  [ids[index], ids[to]] = [ids[to], ids[index]];
  return ids;
}

/** Order after dropping the rule at `from` onto position `to`. */
export function dropIds(rules: Pick<Rule, "id">[], from: number, to: number): string[] | null {
  if (from === to || from < 0 || to < 0 || from >= rules.length || to >= rules.length) return null;
  const ids = rules.map((r) => r.id);
  const [moved] = ids.splice(from, 1);
  ids.splice(to, 0, moved);
  return ids;
}

const FIELD: Record<RuleField, () => string> = {
  from: () => tr("sender", "remitente"),
  to: () => tr("recipient", "destinatario"),
  subject: () => tr("subject", "asunto"),
  fromAddress: () => tr("sender address", "dirección del remitente"),
  toAddress: () => tr("recipient address", "dirección del destinatario"),
};

export const fieldLabel = (field: RuleField) => FIELD[field]();

export function conditionText(c: RuleCondition): string {
  const op = c.op === "equals" ? tr("is", "es") : tr("contains", "contiene");
  return `${fieldLabel(c.field)} ${op} “${c.value}”`;
}

export function actionText(a: RuleAction): string {
  switch (a.type) {
    case "move":
      return tr(`move to ${a.folder}`, `mover a ${a.folder}`);
    case "markRead":
      return tr("mark as read", "marcar como leído");
    case "flag":
      return tr("flag", "destacar");
    case "junk":
      return tr("mark as junk", "marcar como no deseado");
  }
}

/** One-line summary shown under the rule's name in Settings. */
export function describeRule(rule: Rule): string {
  const joiner = rule.match === "all" ? tr(" and ", " y ") : tr(" or ", " o ");
  const conditions = rule.conditions.map(conditionText).join(joiner);
  const actions = rule.actions.map(actionText).join(", ");
  return tr(`If ${conditions}: ${actions}`, `Si ${conditions}: ${actions}`);
}

/** Toast text for the result of "apply to existing mail", including a partial run. */
export function appliedText(result: Pick<ApplyRuleResult, "matched" | "moved"> & Partial<Pick<ApplyRuleResult, "markedDeleted" | "errors">>): string {
  const { matched, moved } = result;
  if (!matched) return tr("No existing messages matched this rule.", "Ningún mensaje existente coincide con esta regla.");
  let text = tr(
    `Rule applied to ${matched} existing ${matched === 1 ? "message" : "messages"} (${moved} moved).`,
    `Regla aplicada a ${matched} ${matched === 1 ? "mensaje existente" : "mensajes existentes"} (${moved} movidos).`,
  );
  const marked = result.markedDeleted ?? 0;
  if (marked) {
    text += tr(
      ` ${marked} copied but still marked as deleted in the Inbox.`,
      ` ${marked} copiados pero aún marcados como eliminados en la Bandeja de entrada.`,
    );
  }
  const errors = result.errors ?? [];
  if (errors.length) text += tr(` Some actions failed: ${problemMessage(errors[0])}`, ` Algunas acciones fallaron: ${problemMessage(errors[0])}`);
  return text;
}

/** Whether a run only partly worked (so it is shown as a problem, not as a success). */
export const appliedPartially = (result: Pick<ApplyRuleResult, "errors">): boolean => (result.errors ?? []).length > 0;
