// Pure helpers for mail rules: the quick "create rule" dialog, the settings editor and the list.
import { folderLabel } from "./format";
import { tr } from "./locale.svelte";
import type { Address, Folder, Rule, RuleAction, RuleCondition, RuleField } from "./types";

export const MAX_RULE_ITEMS = 10;

/** What a right-click on a message passes to the dialog. */
export interface RuleSeed {
  accountId: string;
  /** The sender's address; the condition is prefilled with it. */
  email: string;
}

/** The sender address of a message, or null when it has none. */
export function senderOf(from: Address[] | undefined): string | null {
  const email = from?.[0]?.email?.trim();
  return email ? email : null;
}

/** Seed for "Create rule…" on a message: its account (unified rows carry one) and sender. */
export function seedFromMessage(message: { accountId?: string; from: Address[] }, currentAccountId: string | null): RuleSeed | null {
  const email = senderOf(message.from);
  const accountId = message.accountId ?? currentAccountId;
  return email && accountId ? { accountId, email } : null;
}

/** Default rule name; independent of the language so it stays meaningful when it is listed later. */
export function defaultRuleName(email: string, folder: string): string {
  return folder ? `${email} → ${folder}` : email;
}

export interface QuickRuleInput {
  accountId: string;
  email: string;
  folder: string;
  markRead: boolean;
}

/** The rule saved by the quick dialog: sender equals the address → (mark read, then) move. */
export function buildQuickRule(input: QuickRuleInput): Rule {
  const actions: RuleAction[] = [];
  if (input.markRead) actions.push({ type: "markRead" });
  actions.push({ type: "move", folder: input.folder });
  return {
    id: "",
    accountId: input.accountId,
    enabled: true,
    name: defaultRuleName(input.email.trim(), input.folder),
    conditions: [{ field: "from", op: "equals", value: input.email.trim() }],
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

/** A message for the first thing wrong with a rule being edited, or null. */
export function ruleProblem(rule: Rule): string | null {
  if (!rule.name.trim()) return tr("Give the rule a name.", "Ponle un nombre a la regla.");
  if (!rule.conditions.length || rule.conditions.some((c) => !c.value.trim())) {
    return tr("Every condition needs a value.", "Cada condición necesita un valor.");
  }
  if (!rule.actions.length) return tr("Add at least one action.", "Agrega al menos una acción.");
  if (rule.actions.some((a) => a.type === "move" && !a.folder.trim())) return tr("Choose the folder to move to.", "Elige la carpeta de destino.");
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

/** Toast text for the result of "apply to existing mail". */
export function appliedText(matched: number, moved: number): string {
  if (!matched) return tr("No existing messages matched this rule.", "Ningún mensaje existente coincide con esta regla.");
  return tr(
    `Rule applied to ${matched} existing ${matched === 1 ? "message" : "messages"} (${moved} moved).`,
    `Regla aplicada a ${matched} ${matched === 1 ? "mensaje existente" : "mensajes existentes"} (${moved} movidos).`,
  );
}
