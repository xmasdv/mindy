// Dev-only in-memory backend used when the UI runs in a plain browser (no Tauri).
// Loaded lazily by api.ts only when `window.__TAURI_INTERNALS__` is absent and in dev mode.
import type {
  AccountUpdateInput,
  Account,
  Address,
  CachedRow,
  ConversationAction,
  ConversationCursor,
  ConversationPage,
  ConversationRow,
  DraftDetail,
  DraftRef,
  DraftSaved,
  Folder,
  FolderRef,
  FolderRole,
  Identity,
  ImipReplyInput,
  MessageDetail,
  MessagePage,
  MessageRef,
  NewPasswordAccount,
  OutgoingMessage,
  Rule,
  Signature,
  SignaturesData,
  SendResult,
  ServerRow,
  SpecialFolders,
  UndoOutcome,
  UnifiedPage,
} from "./types";
import type { Contact, ContactSettings, DuplicateAction, Group, ImportPreview, ImportSummary, PhotoInput, PreviewRow, ProblemCode, RowDecision, RowProblem, RowStatus } from "./ipc-types.generated";
import { applyMapping, SPECIAL_ROLES } from "./special-folders";

type Args = Record<string, unknown>;

interface MockMessage extends ServerRow {
  cc: Address[];
  messageId: string;
  html: string;
  text: string;
}

const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

const trusted: string[] = [];

interface MockUndoGroup {
  id: number;
  sourceAccountId: string;
  sourceFolder: string;
  destAccountId: string;
  destFolder: string;
  destUids: number[];
}

const MOCK_UNDO_CAP = 10;
let nextUndoGroupId = 1;
const mockUndoGroups: MockUndoGroup[] = [];

function recordMockUndo(
  sourceAccountId: string,
  sourceFolder: string,
  destAccountId: string,
  destFolder: string,
  destUids: number[],
): number | null {
  if (!destUids.length) return null;
  const id = nextUndoGroupId++;
  mockUndoGroups.push({ id, sourceAccountId, sourceFolder, destAccountId, destFolder, destUids });
  while (mockUndoGroups.length > MOCK_UNDO_CAP) mockUndoGroups.shift();
  return id;
}

const accounts: Account[] = [
  {
    id: "demo-1",
    displayName: "Ada Lovelace",
    email: "ada@example.com",
    username: "ada@example.com",
    imap: { host: "imap.example.com", port: 993, security: "tls" },
    smtp: { host: "smtp.example.com", port: 465, security: "tls" },
    auth: "password",
  },
  {
    id: "demo-2", displayName: "Grace Hopper", email: "grace@example.test", username: "grace@example.test",
    imap: { host: "imap.example.test", port: 993, security: "tls" },
    smtp: { host: "smtp.example.test", port: 465, security: "tls" }, auth: "password",
  },
];

// Browser preview only: synthetic settings in memory, never mail-derived.
const identities = new Map<string, Identity[]>([
  ["demo-1", [{ id: "demo-alias-1", displayName: "Ada Work", email: "ada-work@example.test", replyTo: "team@example.test" }]],
  ["demo-2", [{ id: "demo-alias-2", displayName: "Grace Work", email: "grace-work@example.test", replyTo: null }]],
]);
let nextIdentity = 0;
function identityAccount(id: string): Identity[] {
  if (!accounts.some((a) => a.id === id)) throw accountNotFound();
  return identities.get(id) ?? [];
}

// Browser preview only: rules in memory, evaluated like src-tauri/src/rules.rs.
const rules = new Map<string, Rule[]>();
let nextRule = 0;
function ruleAccount(id: string): Rule[] {
  if (!accounts.some((a) => a.id === id)) throw accountNotFound();
  return rules.get(id) ?? [];
}

function normalizeRule(input: Rule): Rule {
  const control = /[\x00-\x1f\x7f]/;
  const rule: Rule = {
    ...input,
    name: input.name.trim(),
    conditions: input.conditions.map((c) => ({ ...c, value: c.value.trim() })),
    actions: input.actions.map((a) => (a.type === "move" ? { ...a, folder: a.folder.trim() } : { ...a })),
  };
  if (!rule.accountId.trim()) throw appError("invalid", "A rule needs an account", "rule_account");
  if (!rule.name || rule.name.length > 100 || control.test(rule.name)) throw appError("invalid", "Give the rule a name (up to 100 characters)", "rule_name");
  if (!rule.conditions.length || rule.conditions.length > 10) throw appError("invalid", "A rule needs between 1 and 10 conditions", "rule_conditions");
  if (rule.conditions.some((c) => !c.value || c.value.length > 256 || control.test(c.value))) throw appError("invalid", "Every condition needs a value (up to 256 characters)", "rule_condition_value");
  if (!rule.actions.length || rule.actions.length > 10) throw appError("invalid", "A rule needs between 1 and 10 actions", "rule_actions");
  if (rule.actions.some((a) => a.type === "move" && (!a.folder || a.folder.length > 256 || control.test(a.folder)))) throw appError("invalid", "Choose the folder to move to", "rule_move_folder");
  return rule;
}

function ruleMatches(rule: Rule, m: ServerRow): boolean {
  const people = (list: Address[]) => list.flatMap((a) => (a.name?.trim() ? [a.email, a.name] : [a.email]));
  const emails = (list: Address[]) => list.map((a) => a.email);
  const texts = (field: string) => {
    if (field === "subject") return [m.subject];
    if (field === "fromAddress") return emails(m.from);
    if (field === "toAddress") return emails(m.to);
    return people(field === "from" ? m.from : m.to);
  };
  const test = (c: Rule["conditions"][number]) => {
    const wanted = c.value.trim().toLowerCase();
    const exact = c.field === "fromAddress" || c.field === "toAddress";
    return texts(c.field).some((t) => (c.op === "equals" || exact ? t.trim().toLowerCase() === wanted : t.toLowerCase().includes(wanted)));
  };
  return rule.conditions.length > 0 && (rule.match === "all" ? rule.conditions.every(test) : rule.conditions.some(test));
}

function foldersFor(): Folder[] {
  const f = (path: string, role: FolderRole | null = null, selectable = true): Folder => ({
    path,
    name: path.split("/").pop() ?? path,
    delimiter: "/",
    role,
    selectable,
  });
  return [
    f("INBOX", "inbox"),
    f("Drafts", "drafts"),
    f("Sent", "sent"),
    f("Archive", "archive"),
    f("Junk", "junk"),
    f("Trash", "trash"),
    f("Projects", null, false),
    f("Projects/Mindy"),
    f("Projects/Website"),
    f("Receipts"),
  ];
}

// Browser preview: each account keeps its own folder list and manual special-folder mapping.
// demo-2 has no recognizable Trash ("Basura"), so deleting there asks which folder it is.
const folderLists = new Map<string, Folder[]>();
const mockMappings = new Map<string, SpecialFolders>();
function accountFolders(accountId: string): Folder[] {
  let list = folderLists.get(accountId);
  if (!list) {
    list = foldersFor().map((f) => (accountId === "demo-2" && f.path === "Trash" ? { ...f, path: "Basura", name: "Basura", role: null } : f));
    folderLists.set(accountId, list);
  }
  return list;
}
function resolvedFolders(accountId: string): Folder[] {
  return applyMapping(accountFolders(accountId), mockMappings.get(accountId) ?? {});
}
const leafOf = (path: string) => path.split("/").pop() ?? path;
const inTree = (path: string, root: string) => path === root || path.startsWith(root + "/");
/** Moves a folder (and its subfolders and messages) to a new path. */
function relocate(accountId: string, from: string, to: string) {
  const list = accountFolders(accountId);
  for (const f of list) {
    if (!inTree(f.path, from)) continue;
    const next = to + f.path.slice(from.length);
    for (const [key, value] of [...store.entries()]) {
      if (key === `${accountId}|${f.path}`) { store.delete(key); store.set(`${accountId}|${next}`, value); }
    }
    f.path = next;
    f.name = leafOf(next);
  }
}

const people: Address[] = [
  { name: "Grace Hopper", email: "grace@navy.example" },
  { name: "Alan Turing", email: "alan@bletchley.example" },
  { name: "Katherine Johnson", email: "katherine@nasa.example" },
  { name: null, email: "notifications@github.example" },
  { name: "Linus T.", email: "linus@kernel.example" },
  { name: "Margaret Hamilton", email: "margaret@apollo.example" },
];

const subjects = [
  "Quarterly planning notes",
  "Re: Compiler meeting moved to Thursday",
  "Your invoice #4821 is ready",
  "Lunch on Friday?",
  "[mindy] New issue: folder tree collapses on refresh",
  "Draft: launch announcement",
  "Trip photos 🌄",
  "Security alert: new sign-in",
  "Fwd: Contract for review",
  "Weekly digest",
];

const signatureData: SignaturesData = {
  signatures: [
    { id: "sig-1", name: "Work", html: "<p><b>Ada Lovelace</b><br>Analytical Engines Ltd.</p>" },
    { id: "sig-2", name: "Personal", html: "<p>Ada</p>" },
  ],
  defaults: { "demo-1": "sig-1" },
  replyDefaults: { "demo-1": "sig-2" },
};

const store = new Map<string, MockMessage[]>();
// Browser preview only: what a server draft holds beyond a normal message.
const draftExtras = new Map<number, { bcc: Address[]; identityId: string | null; inReplyTo: string | null }>();
let notificationsEnabled = true;
let notificationSound = true;
let brandLogosEnabled = true;
let listAuthenticityMarker = true;
const general = { keepInTray: true, autostart: false, conversations: false };
let nextUid = 5000;

function makeMessages(folder: string, count: number): MockMessage[] {
  const now = Date.now();
  const list: MockMessage[] = [];
  for (let i = 0; i < count; i++) {
    const from = people[i % people.length];
    const subject = subjects[i % subjects.length];
    const uid = count - i + 100;
    const date = new Date(now - i * 1000 * 60 * 47 * (1 + (i % 3))).toISOString();
    const text = `Hi Ada,\n\nThis is sample message ${uid} in ${folder}.\nIt only exists in the browser preview.\n\nBest,\n${from.name ?? from.email}`;
    list.push({
      uid,
      subject,
      from: [from],
      to: [{ name: "Ada Lovelace", email: "ada@example.com" }],
      cc: i % 4 === 0 ? [{ name: "Charles Babbage", email: "charles@engine.example" }] : [],
      date,
      seen: i > 6 && i % 5 !== 0,
      flagged: i % 9 === 2,
      answered: i % 11 === 3,
      hasAttachments: uid % 4 === 0,
      size: 2048 + i * 13,
      senderVerified: i % 3 !== 0,
      messageId: `<mock-${uid}@example.com>`,
      text,
      html:
        `<h2 style="margin-top:0">${subject}</h2>` +
        `<p>Hi Ada,</p><p>This is sample message <b>${uid}</b> in <i>${folder}</i>. ` +
        `It only exists in the browser preview. Here is <a href="https://example.com/docs">a link</a> ` +
        `and an <a href="mailto:grace@navy.example">email link</a>.</p>` +
        `<blockquote>Quoted text from an earlier message, rendered in the sandboxed frame.</blockquote>` +
        `<table style="border-collapse:collapse;margin:12px 0"><tr><td style="border:1px solid #ccc;padding:6px">Cell A</td>` +
        `<td style="border:1px solid #ccc;padding:6px">Cell B</td></tr></table>` +
        (i % 3 === 0 ? `<p><img src="https://example.com/tracker.png" alt="remote image"></p>` : "") +
        // Wide newsletter layout (fixed 900px table) to exercise the frame's horizontal scroll.
        (i % 7 === 1 ? `<table width="900" style="width:900px;border-collapse:collapse;background:#f4efe6"><tr><td style="padding:24px;border:1px solid #ccc">Wide newsletter column A</td><td style="padding:24px;border:1px solid #ccc">Wide newsletter column B</td></tr></table>` : "") +
        `<p>Best,<br>${from.name ?? from.email}</p>`,
    });
  }
  return list;
}

function folderMessages(accountId: string, folder: string): MockMessage[] {
  const key = `${accountId}|${folder}`;
  let list = store.get(key);
  if (!list) {
    const counts: Record<string, number> = { INBOX: 137, Sent: 24, Drafts: 2, Junk: 6, Trash: 0 };
    list = makeMessages(folder, counts[folder] ?? 12);
    store.set(key, list);
  }
  return list;
}

/** Same rules as the backend: whitespace collapsed, at most 200 characters. */
function previewOf(text: string): string {
  return text.replace(/\s+/g, " ").trim().slice(0, 200);
}

function summary(m: MockMessage): ServerRow {
  const { uid, subject, from, to, date, seen, flagged, answered, size, senderVerified } = m;
  // Preview only: the list knows which messages carry attachments (see the detail below).
  return { uid, subject, from, to, date, seen, flagged, answered, size, senderVerified, hasAttachments: uid % 4 === 0, preview: previewOf(m.text) };
}

function sorted(list: MockMessage[]) {
  return [...list].sort((a, b) => (b.date ?? "").localeCompare(a.date ?? ""));
}

function str(args: Args, key: string): string {
  return String(args[key] ?? "");
}

/** Parses "Name <a@b>, c@d" entries from the composer into addresses. */
function mockAddresses(list: string[]): Address[] {
  return list.map((entry) => {
    const m = entry.match(/^(.*)<([^>]*)>\s*$/);
    return m ? { name: m[1].trim().replace(/^"|"$/g, "") || null, email: m[2].trim() } : { name: null, email: entry.trim() };
  });
}

const MOCK_UID_VALIDITY = 1;

/** A typed IPC error, like the backend's `AppError` (`kind` is what the interface reads; `message` is for logs). */
function appError(kind: string, message: string, detail?: string) {
  return { kind, message, ...(detail === undefined ? {} : { detail }) };
}

/** The backend's `AccountNotFound` (kind `not_found`). */
function accountNotFound() {
  return appError("not_found", "Account not found", "account");
}

/** Like the backend's single `select_bound`: a ref needs a generation and it must be the current one. */
function checkRef(ref: { uidValidity?: unknown } | null | undefined) {
  if (!ref || typeof ref.uidValidity !== "number") throw appError("invalid", "A message ref needs its UIDVALIDITY");
  if (ref.uidValidity !== MOCK_UID_VALIDITY) throw appError("stale_folder", "The folder changed on the server");
}

/** The refs of a command, all validated; they must share one folder. */
function refsOf(args: Args): MessageRef[] {
  const refs = args.messages as MessageRef[] | undefined;
  if (!refs?.length) throw appError("invalid", "No messages given");
  for (const ref of refs) checkRef(ref);
  if (refs.some((r) => r.accountId !== refs[0].accountId || r.folder !== refs[0].folder)) throw appError("invalid", "Refs from several folders");
  return refs;
}

function toCachedRow(m: MockMessage): CachedRow {
  const { to: _to, size: _size, hasAttachments: _has, ...row } = summary(m);
  return row;
}

/** Browser preview conversations: groups two related INBOX messages into one thread when conversation mode is on. */
function buildMockConversations(accountId: string, folder: string): ConversationRow[] {
  const list = sorted(folderMessages(accountId, folder));
  let groupedLead = -1;
  let groupedOlder = -1;
  if (folder === "INBOX") {
    const matches: number[] = [];
    for (let i = 0; i < list.length && matches.length < 2; i++) {
      if (list[i].subject === "Re: Compiler meeting moved to Thursday") matches.push(i);
    }
    if (matches.length === 2) {
      [groupedLead, groupedOlder] = matches;
    }
  }
  const rows: ConversationRow[] = [];
  for (let i = 0; i < list.length; i++) {
    if (i === groupedOlder) continue;
    const m = list[i];
    if (i === groupedLead && groupedOlder >= 0) {
      const older = list[groupedOlder];
      const s = summary(m);
      rows.push({
        key: { kind: "server", root: older.messageId },
        source: "headerfallback",
        latest: toCachedRow(m),
        to: s.to,
        hasAttachments: s.hasAttachments,
        count: 2,
        unread: !m.seen || !older.seen,
        members: [refOf(accountId, folder, m.uid), refOf(accountId, folder, older.uid)],
        complete: true,
      });
      continue;
    }
    const s = summary(m);
    rows.push({
      key: { kind: "single", uid: m.uid },
      source: "single",
      latest: toCachedRow(m),
      to: s.to,
      hasAttachments: s.hasAttachments,
      count: 1,
      unread: !m.seen,
      members: [refOf(accountId, folder, m.uid)],
      complete: true,
    });
  }
  return rows;
}

function refOf(accountId: string, folder: string, uid: number): MessageRef {
  return { accountId, folder, uidValidity: MOCK_UID_VALIDITY, uid };
}

let headerCacheEnabled = true;

// Browser preview only: the address book in memory, following the backend's rules (contacts/model.rs,
// contacts/store.rs, commands/contacts.rs) in outline. Photos are kept apart and never sent with the list.
const bookContacts: Contact[] = [];
const bookGroups: Group[] = [];
const bookPhotos = new Map<string, string>();
const bookFrequency = new Map<string, { sent: number; last: string }>();
let bookSettings: ContactSettings = { addOnReply: false, countRecipients: true, defaultCountry: "AR" };
const BOOK_MAX_CONTACTS = 10_000;
const BOOK_MAX_GROUPS = 200;
const BOOK_GROUP_MEMBERS = 500;

/** Trims a single-line field and refuses control characters (CR and LF included). */
function bookLine(value: string, max: number): string {
  const text = value.trim();
  if (/[\u0000-\u001f\u007f]/.test(text)) throw appError("invalid", "a field contains a control character");
  if (text.length > max) throw appError("invalid", `a field is longer than ${max} characters`);
  return text;
}

/** Plain address syntax as the backend's `valid_email`: one `@`, a dotted domain, no spaces or control characters. */
function previewEmail(value: string): boolean {
  const at = value.indexOf("@");
  const domain = value.slice(at + 1);
  return (
    at > 0 &&
    value.length <= 254 &&
    !value.includes("@", at + 1) &&
    !/[\s\u0000-\u001f\u007f]/.test(value) &&
    domain.includes(".") &&
    !domain.startsWith(".") &&
    !domain.endsWith(".")
  );
}

/** Recomputes every contact's group ids from the groups' members. */
function relinkBook() {
  for (const contact of bookContacts) {
    contact.groups = bookGroups.filter((g) => g.members.includes(contact.id)).map((g) => g.id);
  }
}

/** Validates everything first; a refused contact changes nothing. */
function savePreviewContact(input: Contact, photo: PhotoInput | null): Contact {
  const emails = input.emails.map((e) => ({ label: bookLine(e.label, 32) || "other", value: bookLine(e.value, 254) }));
  if (emails.some((e) => !previewEmail(e.value))) throw appError("invalid", "an address is not valid");
  if (emails.length > 20) throw appError("invalid", "a contact has at most 20 addresses");
  const displayName = bookLine(input.displayName, 200) || emails[0]?.value || "";
  if (!displayName) throw appError("invalid", "a contact needs a name or an email address");
  if (input.groups.some((id) => !bookGroups.some((g) => g.id === id))) throw appError("invalid", "a group does not exist");
  const existing = bookContacts.find((c) => c.id === input.id);
  if (!existing && bookContacts.length >= BOOK_MAX_CONTACTS) throw appError("too_large", "the address book is full");
  const optional = (value: string | null) => (value === null ? null : bookLine(value, 200) || null);
  // Birthday and anniversary: YYYY-MM-DD or --MM-DD (the backend also checks the calendar day).
  const day = (value: string | undefined) => {
    const text = value?.trim() ?? "";
    if (!text) return undefined;
    if (!/^(\d{4}-\d{2}-\d{2}|--\d{2}-\d{2})$/.test(text)) throw appError("invalid", "a date must be YYYY-MM-DD or --MM-DD");
    return text;
  };
  const labeledList = (items: { label: string; value: string }[] | undefined, max: number) =>
    (items ?? []).slice(0, max).map((item) => ({ label: bookLine(item.label, 32) || "other", value: bookLine(item.value, 254) }));
  let hasPhoto = existing?.hasPhoto ?? false;
  let uri: string | null = null;
  if (photo?.kind === "upload") {
    try {
      atob(photo.dataBase64);
    } catch {
      throw appError("invalid", "the photo is not valid base64");
    }
    uri = `data:image/jpeg;base64,${photo.dataBase64}`;
    hasPhoto = true;
  } else if (photo?.kind === "remove") hasPhoto = false;
  const id = existing?.id ?? (input.id || crypto.randomUUID());
  const saved: Contact = {
    ...input,
    id,
    uid: input.uid || crypto.randomUUID(),
    displayName,
    given: optional(input.given),
    family: optional(input.family),
    emails,
    phones: input.phones.map((p) => ({ label: bookLine(p.label, 32) || "other", value: bookLine(p.value, 64) })),
    org: optional(input.org),
    title: optional(input.title),
    notes: input.notes?.trim() || null,
    nickname: optional(input.nickname ?? null) ?? undefined,
    department: optional(input.department ?? null) ?? undefined,
    birthday: day(input.birthday),
    anniversary: day(input.anniversary),
    addresses: (input.addresses ?? []).slice(0, 20).map((a) => ({
      label: bookLine(a.label, 32) || "other",
      street: optional(a.street ?? null) ?? undefined,
      city: optional(a.city ?? null) ?? undefined,
      region: optional(a.region ?? null) ?? undefined,
      postalCode: optional(a.postalCode ?? null) ?? undefined,
      country: optional(a.country ?? null) ?? undefined,
    })),
    websites: (input.websites ?? []).slice(0, 20).map((w) => {
      if (!/^https?:\/\/\S+$/i.test(w.value.trim())) throw appError("invalid", "a website must start with http:// or https://");
      return { label: bookLine(w.label, 32) || "other", value: w.value.trim() };
    }),
    handles: labeledList(input.handles, 20),
    related: (input.related ?? []).slice(0, 20).map((r) => ({ label: bookLine(r.label, 32) || "other", name: bookLine(r.name, 200) })).filter((r) => r.name),
    hasPhoto,
    groups: input.groups,
    updated: new Date().toISOString(),
  };
  const index = bookContacts.findIndex((c) => c.id === id);
  if (index < 0) bookContacts.push(saved);
  else bookContacts[index] = saved;
  if (uri) bookPhotos.set(id, uri);
  else if (photo?.kind === "remove") bookPhotos.delete(id);
  for (const group of bookGroups) {
    group.members = group.members.filter((m) => m !== id);
    if (saved.groups.includes(group.id)) group.members.push(id);
  }
  relinkBook();
  return structuredClone(saved);
}

/** Validates everything first; a member must be a contact in the book. */
function savePreviewGroup(input: Group): Group {
  const name = bookLine(input.name, 80);
  if (!name) throw appError("invalid", "a group needs a name");
  const members = [...new Set(input.members)];
  if (members.length > BOOK_GROUP_MEMBERS) throw appError("invalid", "a group has at most 500 members");
  if (members.some((m) => !bookContacts.some((c) => c.id === m))) throw appError("invalid", "a group member is not in the address book");
  const saved: Group = { id: input.id || crypto.randomUUID(), name, members };
  const index = bookGroups.findIndex((g) => g.id === saved.id);
  if (index < 0) {
    if (bookGroups.length >= BOOK_MAX_GROUPS) throw appError("too_large", "there are too many groups");
    bookGroups.push(saved);
  } else bookGroups[index] = saved;
  relinkBook();
  return structuredClone(saved);
}

/** Removes the draft only when it is exactly this account's message in this folder generation. */
function removeDraft(accountId: string, ref: DraftRef | null | undefined): boolean {
  if (!ref || ref.accountId !== accountId || ref.folder !== "Drafts" || ref.uidValidity !== MOCK_UID_VALIDITY) return false;
  const list = folderMessages(accountId, "Drafts");
  if (!list.some((m) => m.uid === ref.uid)) return false;
  store.set(`${accountId}|Drafts`, list.filter((m) => m.uid !== ref.uid));
  draftExtras.delete(ref.uid);
  return true;
}

/** Browser preview only: the rows of the sample import the last preview showed, for its commit. */
let sampleImportRows: PreviewRow[] = [];

/** Browser preview only: a sample Google export. A row with `dupOf` matches the book's contact of that index, when there is one. */
const SAMPLE_IMPORT: { name: string; email: string | null; dupOf?: number; problem?: ProblemCode }[] = [
  { name: "Lucía Fernández", email: "lucia.fernandez@example.com" },
  { name: "Ana García", email: "ana.garcia@acme.example", dupOf: 0 },
  { name: "Tomás Ibarra", email: null, problem: "invalid_value" },
  { name: "Susana Ruiz", email: "susana.ruiz@mail.example", dupOf: 1 },
  { name: "", email: null, problem: "no_name" },
  { name: "Martín Gómez", email: "martin.gomez@example.com" },
];

function sampleImport(): ImportPreview {
  sampleImportRows = SAMPLE_IMPORT.map((row, index) => {
    const existing = row.dupOf !== undefined ? bookContacts[row.dupOf] : undefined;
    const status: RowStatus = row.problem === "no_name" ? "dropped" : existing ? "duplicate" : "new";
    return {
      index,
      line: index + 2,
      status,
      problem: row.problem ?? null,
      name: row.name,
      email: row.email,
      matches: existing?.displayName ?? null,
    };
  });
  const count = (status: RowStatus) => sampleImportRows.filter((row) => row.status === status).length;
  return {
    importId: "preview-import",
    format: "google",
    total: sampleImportRows.length,
    newCount: count("new"),
    duplicateCount: count("duplicate"),
    problemCount: sampleImportRows.filter((row) => row.problem !== null).length,
    rows: sampleImportRows,
    rowsTruncated: false,
  };
}

/** Same arithmetic as the backend's commit: a duplicate takes its own choice, else the default. */
function commitSampleImport(args: Args): ImportSummary {
  const defaultAction = (args.defaultAction ?? "merge") as DuplicateAction;
  const overrides = new Map(((args.overrides ?? []) as RowDecision[]).map((d) => [d.index, d.action]));
  let imported = 0;
  let merged = 0;
  let skipped = 0;
  const failed: RowProblem[] = [];
  for (const row of sampleImportRows) {
    if (row.status === "dropped") {
      failed.push({ line: row.line, problem: row.problem ?? "invalid" });
    } else if (row.status === "new") {
      imported += 1;
    } else {
      const action = overrides.get(row.index) ?? defaultAction;
      if (action === "merge") merged += 1;
      else if (action === "skip") skipped += 1;
      else imported += 1;
    }
  }
  sampleImportRows = [];
  return { imported, merged, skipped, failed, failedCount: failed.length, photosFailed: 0 };
}

export async function mockInvoke(command: string, args: Args): Promise<unknown> {
  await wait(command === "add_google_account" || command === "add_microsoft_account" ? 2500 : 180 + Math.random() * 220);
  switch (command) {
    case "list_accounts":
      return accounts;
    case "google_sign_in_available":
      return true;
    case "microsoft_sign_in_available":
      return false;
    case "discover_mail_settings": {
      const domain = String(args.email ?? "").split("@").pop()?.toLowerCase() ?? "";
      if (domain !== "gmail.com") return null;
      return {
        source: "builtin",
        username: String(args.email),
        imap: { host: "imap.gmail.com", port: 993, security: "tls" },
        smtp: { host: "smtp.gmail.com", port: 465, security: "tls" },
      };
    }
    case "add_password_account": {
      const input = args.input as NewPasswordAccount;
      if (input.password === "wrong") throw appError("auth", "IMAP login failed: authentication failed");
      const account: Account = {
        id: `demo-${accounts.length + 1}-${Date.now()}`,
        displayName: input.displayName,
        email: input.email,
        username: input.username ?? input.email,
        imap: input.imap,
        smtp: input.smtp,
        auth: "password",
      };
      accounts.push(account);
      return account;
    }
    case "add_google_account": {
      const email = (args.loginHint as string | null) ?? "someone@gmail.com";
      const account: Account = {
        id: `google-${Date.now()}`,
        displayName: email.split("@")[0],
        email,
        username: email,
        imap: { host: "imap.gmail.com", port: 993, security: "tls" },
        smtp: { host: "smtp.gmail.com", port: 465, security: "tls" },
        auth: "google-oauth",
      };
      accounts.push(account);
      return account;
    }
    case "add_microsoft_account": {
      const kind = args.kind as "personal" | "work" | null | undefined;
      const isWork = kind === "work";
      const email = (args.loginHint as string | null) ?? (isWork ? "someone@company.com" : "someone@outlook.com");
      const account: Account = {
        id: `microsoft-${Date.now()}`,
        displayName: email.split("@")[0],
        email,
        username: email,
        imap: { host: "outlook.office365.com", port: 993, security: "tls" },
        smtp: { host: isWork ? "smtp.office365.com" : "smtp-mail.outlook.com", port: 587, security: "starttls" },
        auth: isWork ? "microsoft-work-oauth" : "microsoft-oauth",
      };
      accounts.push(account);
      return account;
    }
    case "update_account": {
      const input = args.input as AccountUpdateInput;
      const account = accounts.find((a) => a.id === input.id);
      if (!account) throw accountNotFound();
      if (input.password === "wrong") throw appError("auth", "Sign-in failed: authentication failed");
      account.displayName = input.displayName;
      if (account.auth === "password") {
        account.username = input.username;
        account.imap = input.imap;
        account.smtp = input.smtp;
      }
      return account;
    }
    case "retry_account":
    case "reauth_account":
    case "cancel_sign_in":
      return null;
    case "auth_paused_accounts":
      return [];
    case "rate_limited_accounts":
      return {};
    case "reorder_accounts": {
      const ids = args.ids as string[];
      if (new Set(ids).size !== ids.length || ids.some((id) => !accounts.some((a) => a.id === id)) || ids.length !== accounts.length) {
        throw appError("invalid", "The new order must list every account once", "account_order");
      }
      const next = ids.map((id) => accounts.find((a) => a.id === id)!);
      accounts.splice(0, accounts.length, ...next);
      return [...accounts];
    }
    case "remove_account": {
      const accountId = str(args, "accountId");
      const i = accounts.findIndex((a) => a.id === accountId);
      if (i >= 0) accounts.splice(i, 1);
      identities.delete(accountId);
      rules.delete(accountId);
      for (let j = mockUndoGroups.length - 1; j >= 0; j--) {
        if (mockUndoGroups[j].sourceAccountId === accountId || mockUndoGroups[j].destAccountId === accountId) {
          mockUndoGroups.splice(j, 1);
        }
      }
      return null;
    }
    case "list_folders":
      return resolvedFolders(str(args, "accountId"));
    case "get_special_folders": {
      const accountId = str(args, "accountId");
      if (!accounts.some((a) => a.id === accountId)) throw accountNotFound();
      const detected: SpecialFolders = {};
      for (const role of SPECIAL_ROLES) {
        const found = accountFolders(accountId).find((f) => f.role === role && f.selectable);
        if (found) detected[role] = found.path;
      }
      return { mapping: { ...(mockMappings.get(accountId) ?? {}) }, detected };
    }
    case "set_special_folders": {
      const accountId = str(args, "accountId");
      if (!accounts.some((a) => a.id === accountId)) throw accountNotFound();
      const requested = (args.mapping ?? {}) as SpecialFolders;
      const next: SpecialFolders = {};
      for (const role of SPECIAL_ROLES) {
        const path = requested[role];
        if (!path) continue;
        if (!accountFolders(accountId).some((f) => f.path === path && f.selectable && f.role !== "inbox")) throw appError("invalid", `“${path}” is not a folder of this account`, "special_folder_unknown");
        next[role] = path;
      }
      mockMappings.set(accountId, next);
      return null;
    }
    case "create_folder": {
      const accountId = str(args, "accountId");
      const name = str(args, "name");
      if (accountFolders(accountId).some((f) => f.path === name)) throw appError("invalid", "That folder already exists", "folder_exists");
      accountFolders(accountId).push({ path: name, name: leafOf(name), delimiter: "/", role: null, selectable: true });
      return null;
    }
    case "rename_folder": {
      relocate(str(args, "accountId"), str(args, "folder"), str(args, "name"));
      return null;
    }
    case "delete_folder": {
      const accountId = str(args, "accountId");
      const root = str(args, "folder");
      folderLists.set(accountId, accountFolders(accountId).filter((f) => !inTree(f.path, root)));
      return null;
    }
    case "move_folder": {
      const folder = str(args, "folder");
      const parent = args.parent ? String(args.parent) : null;
      relocate(str(args, "accountId"), folder, parent ? `${parent}/${leafOf(folder)}` : leafOf(folder));
      return null;
    }
    case "folder_snapshot": {
      const list = folderMessages(str(args, "accountId"), str(args, "folder"));
      return { count: list.length, uidValidity: MOCK_UID_VALIDITY, maxUid: list.reduce((max, m) => Math.max(max, m.uid), 0) };
    }
    case "empty_folder": {
      const target = args.folder as FolderRef;
      checkRef(target);
      const { accountId, folder } = target;
      const role = resolvedFolders(accountId).find((f) => f.path === folder)?.role;
      if (role !== "trash" && role !== "junk") throw appError("invalid", "Only Trash and Junk folders can be emptied");
      // Like the backend: only up to the confirmed highest UID; mail that arrived later stays.
      const maxUid = Number(args.maxUid);
      const list = folderMessages(accountId, folder);
      const doomed = list.filter((m) => m.uid <= maxUid);
      store.set(`${accountId}|${folder}`, list.filter((m) => m.uid > maxUid));
      return doomed.length;
    }
    case "mark_folder_read": {
      const list = folderMessages(str(args, "accountId"), str(args, "folder"));
      const unread = list.filter((m) => !m.seen);
      for (const m of unread) m.seen = true;
      return unread.length;
    }
    case "list_messages": {
      const list = sorted(folderMessages(str(args, "accountId"), str(args, "folder")));
      const page = Number(args.page);
      const pageSize = Number(args.pageSize);
      const slice = list.slice(page * pageSize, page * pageSize + pageSize).map(summary);
      return { folder: str(args, "folder"), total: list.length, page, pageSize, uidValidity: MOCK_UID_VALIDITY, messages: slice } satisfies MessagePage;
    }
    case "cached_messages": {
      const rows = sorted(folderMessages(str(args, "accountId"), str(args, "folder"))).map(summary);
      // Like the real index: no recipients, no size and no attachment metadata.
      return {
        uidValidity: MOCK_UID_VALIDITY,
        messages: rows.map(({ to: _to, size: _size, hasAttachments: _has, ...row }) => row),
      };
    }
    case "list_conversations": {
      const accountId = str(args, "accountId");
      const folder = str(args, "folder");
      const limit = Math.max(1, Number(args.limit) || 50);
      const cursor = (args.cursor as ConversationCursor | null) ?? null;
      const all = buildMockConversations(accountId, folder);
      const start = cursor ? all.findIndex((r) => r.latest.uid === cursor.uid) + 1 : 0;
      const rows = all.slice(start, start + limit);
      const last = rows.at(-1);
      const next: ConversationCursor | null =
        last && start + rows.length < all.length
          ? { date: last.latest.date, uid: last.latest.uid, key: last.key }
          : null;
      return { rows, next } satisfies ConversationPage;
    }
    case "conversation_members": {
      const message = args.message as MessageRef | undefined;
      if (!message) return [];
      checkRef(message);
      const found = buildMockConversations(message.accountId, message.folder).find((row) =>
        row.members.some((m) => m.uid === message.uid),
      );
      return found ? found.members : [message];
    }
    case "conversation_action": {
      const refs = refsOf(args);
      const action = str(args, "action") as ConversationAction;
      const { accountId, folder, uidValidity } = refs[0];
      const list = folderMessages(accountId, folder);
      const uids = new Set(refs.map((r) => r.uid));
      if (action === "markRead" || action === "markUnread") {
        for (const m of list) if (uids.has(m.uid)) m.seen = action === "markRead";
      } else if (action === "flag" || action === "unflag") {
        for (const m of list) if (uids.has(m.uid)) m.flagged = action === "flag";
      } else if (action === "move" || action === "archive" || action === "junk" || action === "delete") {
        const trashPath = resolvedFolders(accountId).find((f) => f.role === "trash")?.path ?? null;
        const archivePath = resolvedFolders(accountId).find((f) => f.role === "archive")?.path ?? null;
        const junkPath = resolvedFolders(accountId).find((f) => f.role === "junk")?.path ?? null;
        let target: string | null = null;
        if (action === "move") target = str(args, "target");
        else if (action === "archive") {
          if (!archivePath) throw appError("special_folder_missing", "No Archive folder", "archive");
          target = archivePath;
        } else if (action === "junk") {
          if (!junkPath) throw appError("special_folder_missing", "No Junk folder", "junk");
          target = junkPath;
        } else {
          if (!trashPath) throw appError("special_folder_missing", "No Trash folder", "trash");
          if (folder === trashPath && args.allowPermanent !== true) {
            throw appError("confirm_permanent_delete", "Permanent delete needs confirmation");
          }
          target = folder === trashPath ? null : trashPath;
        }
        const moved = list.filter((m) => uids.has(m.uid));
        store.set(`${accountId}|${folder}`, list.filter((m) => !uids.has(m.uid)));
        let undo: number | undefined;
        if (target && (target !== folder || action === "move")) {
          const copies = moved.map((m) => ({ ...m, seen: action === "junk" ? true : m.seen, uid: nextUid++ }));
          folderMessages(accountId, target).push(...copies);
          const id = recordMockUndo(accountId, folder, accountId, target, copies.map((m) => m.uid));
          if (id !== null) undo = id;
        }
        return {
          applied: refs.length,
          folder: { accountId, folder, uidValidity },
          ...(undo !== undefined ? { undo } : {}),
        };
      }
      return {
        applied: refs.length,
        folder: { accountId, folder, uidValidity },
      };
    }
    case "get_header_cache_enabled":
      return headerCacheEnabled;
    case "set_header_cache_enabled":
      headerCacheEnabled = Boolean(args.enabled);
      return null;
    case "clear_header_cache":
      return null;
    case "folder_status": {
      const accountId = str(args, "accountId");
      return (args.folders as string[]).map((path) => {
        const list = folderMessages(accountId, path);
        return { path, unseen: list.filter((m) => !m.seen).length, total: list.length };
      });
    }
    case "list_unified_inbox": {
      // The mock cursor is a single global offset under the key "*".
      const cursor = args.cursor as Record<string, number> | null;
      const offset = cursor?.["*"] ?? 0;
      const pageSize = Number(args.pageSize);
      const all = accounts
        .flatMap((a) =>
          folderMessages(a.id, "INBOX").map((m) => ({ ...summary(m), accountId: a.id, folder: "INBOX", uidValidity: MOCK_UID_VALIDITY, date: m.date })),
        )
        .sort((a, b) => (b.date ?? "").localeCompare(a.date ?? ""));
      const messages = all.slice(offset, offset + pageSize);
      const next = offset + messages.length;
      return {
        messages,
        cursor: next < all.length ? { "*": next } : null,
        failures: [],
        total: all.length,
      } satisfies UnifiedPage;
    }
    case "search_unified": {
      const criterion = str(args, "criterion");
      if (criterion !== "unseen" && criterion !== "flagged") throw appError("invalid", "Unknown search");
      const limit = args.limit ? Number(args.limit) : 100;
      const all = accounts
        .flatMap((a) =>
          folderMessages(a.id, "INBOX")
            .filter((m) => (criterion === "unseen" ? !m.seen : m.flagged))
            .map((m) => ({ ...summary(m), accountId: a.id, folder: "INBOX", uidValidity: MOCK_UID_VALIDITY })),
        )
        .sort((a, b) => (b.date ?? "").localeCompare(a.date ?? ""));
      return { messages: all.slice(0, limit), cursor: null, failures: [], total: all.length } satisfies UnifiedPage;
    }
    case "search_all": {
      const filters = (args.filters ?? {}) as { from?: string | null; since?: string | null; hasAttachments?: boolean; unread?: boolean };
      const scope = str(args, "scope");
      const q = str(args, "query").trim().toLowerCase();
      const from = (filters.from ?? "").trim().toLowerCase();
      const since = filters.since ? new Date(`${filters.since}T00:00:00`).getTime() : null;
      if (!q && !from && since === null && !filters.hasAttachments && !filters.unread) throw appError("invalid", "Type something to search for or choose a filter.", "search_empty");
      if (since !== null && Number.isNaN(since)) throw appError("invalid", "The date filter must look like 2025-07-01.", "search_date");
      // Preview only: the contacts screens show "Recent emails" for Carlos Méndez. These messages exist only for
      // his address, so the inbox the visual suite reads is unchanged.
      if (q === "carlos.mendez@acme.example" && accounts[0]) {
        const sample = (uid: number, subject: string, days: number) => {
          const m = {
            uid, subject, from: [{ name: "Carlos Méndez", email: "carlos.mendez@acme.example" }], to: [{ name: "Ada Lovelace", email: "ada@example.com" }],
            cc: [], date: new Date(Date.now() - days * 86_400_000).toISOString(), seen: true, flagged: false, answered: false, hasAttachments: false, size: 2048,
            senderVerified: true, text: "Sample message for the contacts screens.", messageId: `<sample-${uid}@preview.example>`, html: "",
          } satisfies MockMessage;
          return { ...summary(m), accountId: accounts[0].id, folder: "INBOX", uidValidity: MOCK_UID_VALIDITY };
        };
        const rows = [sample(9003, "Cierre del trimestre: planilla de compras", 2), sample(9002, "Re: Presupuesto 2027", 9), sample(9001, "Reunión del martes", 21)];
        return { messages: rows, cursor: null, failures: [], total: rows.length } satisfies UnifiedPage;
      }
      const folders = scope === "all"
        ? foldersFor().filter((f) => f.selectable && f.role !== "trash" && f.role !== "junk").map((f) => f.path)
        : ["INBOX"];
      // Simulated: attachments are approximated like the real server search (here: the preview's rule).
      const found = accounts.flatMap((a) =>
        folders.flatMap((folder) =>
          folderMessages(a.id, folder)
            .filter((m) => {
              const s = summary(m);
              if (filters.unread && m.seen) return false;
              if (filters.hasAttachments && !s.hasAttachments) return false;
              if (since !== null && Date.parse(m.date ?? "") < since) return false;
              if (from && !m.from.some((p) => `${p.name ?? ""} ${p.email}`.toLowerCase().includes(from))) return false;
              return !q || m.subject.toLowerCase().includes(q) || m.text.toLowerCase().includes(q) || m.from.some((p) => `${p.name ?? ""} ${p.email}`.toLowerCase().includes(q));
            })
            .map((m) => ({ ...summary(m), accountId: a.id, folder, uidValidity: MOCK_UID_VALIDITY })),
        ),
      ).sort((a, b) => (b.date ?? "").localeCompare(a.date ?? ""));
      return { messages: found.slice(0, 200), cursor: null, failures: [], total: found.length } satisfies UnifiedPage;
    }
    case "set_taskbar_badge":
      return null;
    case "get_notifications_enabled":
      return notificationsEnabled;
    case "set_notifications_enabled":
      notificationsEnabled = Boolean(args.enabled);
      return null;
    case "get_sender_logo":
      // No server is contacted: the preview has no logo artwork, so every sender keeps its initials.
      if (!/^[^@\s]+@[^@\s]+$/.test(str(args, "email"))) throw appError("invalid", "Enter a valid email address", "email_invalid");
      return null;
    case "get_brand_logos_enabled":
      return brandLogosEnabled;
    case "set_brand_logos_enabled":
      brandLogosEnabled = Boolean(args.enabled);
      return null;
    case "clear_brand_logos":
      return null;
    case "get_notification_sound":
      return notificationSound;
    case "set_notification_sound":
      notificationSound = Boolean(args.enabled);
      return null;
    case "set_check_interval": {
      const account = accounts.find((a) => a.id === args.accountId);
      if (!account) throw accountNotFound();
      const minutes = args.minutes == null ? null : Number(args.minutes);
      if (minutes !== null && ![1, 3, 5, 10].includes(minutes)) throw appError("invalid", "Choose 1, 3, 5 or 10 minutes", "check_minutes");
      account.checkMinutes = minutes;
      return null;
    }
    case "send_test_notification":
      return null;
    case "get_general_settings":
      return { ...general };
    case "set_keep_in_tray":
      general.keepInTray = Boolean(args.enabled);
      return null;
    case "set_conversations":
      general.conversations = Boolean(args.enabled);
      return null;
    case "set_autostart":
      general.autostart = Boolean(args.enabled);
      return null;
    case "set_tray_unread":
      return null;
    case "set_window_backdrop":
      return false;
    case "open_compose_window": {
      const accountId = str(args, "accountId");
      const options = (args.options as Record<string, unknown> | null) ?? {};
      const params = new URLSearchParams();
      if (accountId) params.set("accountId", accountId);
      if (typeof options.handoffId === "string" && options.handoffId) params.set("handoffId", options.handoffId);
      if (typeof options.draftFolder === "string" && options.draftFolder) {
        params.set("draftFolder", options.draftFolder);
        if (options.draftUid !== undefined) params.set("draftUid", String(options.draftUid));
        if (options.draftUidValidity !== undefined) params.set("draftUidValidity", String(options.draftUidValidity));
      }
      if (options.mode === "reply" || options.mode === "replyAll" || options.mode === "forward") {
        params.set("mode", options.mode);
      }
      if (typeof options.sourceFolder === "string" && options.sourceFolder) {
        params.set("sourceFolder", options.sourceFolder);
        if (options.sourceUid !== undefined) params.set("sourceUid", String(options.sourceUid));
        if (options.sourceUidValidity !== undefined) params.set("sourceUidValidity", String(options.sourceUidValidity));
      }
      if (accountId && typeof window !== "undefined" && typeof window.open === "function") {
        window.open(`/compose?${params.toString()}`, "_blank");
      }
      return "compose-1";
    }
    case "focus_compose_window":
      return false;
    case "list_compose_windows":
      return [];
    case "open_message_window": {
      const ref = args.message as MessageRef | undefined;
      if (ref && typeof window !== "undefined" && typeof window.open === "function") {
        const params = new URLSearchParams({
          accountId: ref.accountId,
          folder: ref.folder,
          uidValidity: String(ref.uidValidity),
          uid: String(ref.uid),
        });
        window.open(`/message?${params.toString()}`, "_blank");
      }
      return "message-1";
    }
    case "open_local_eml_window": {
      const localId = typeof args.localId === "string" ? args.localId : "";
      if (localId && typeof window !== "undefined" && typeof window.open === "function") {
        const params = new URLSearchParams({ localEmlId: localId });
        window.open(`/message?${params.toString()}`, "_blank");
      }
      return "message-local-1";
    }
    case "focus_message_window":
      return false;
    case "list_message_windows":
      return [];
    case "take_pending_os_opens":
      return [];
    case "get_local_eml":
      throw appError("not_found", "Local message not found", "message");
    case "close_local_eml":
      return null;
    case "search_messages": {
      const q = str(args, "query").toLowerCase();
      const list = sorted(folderMessages(str(args, "accountId"), str(args, "folder"))).filter(
        (m) =>
          m.subject.toLowerCase().includes(q) ||
          m.from.some((a) => (a.name ?? "").toLowerCase().includes(q) || a.email.includes(q)) ||
          m.text.toLowerCase().includes(q),
      );
      const messages = list.slice(0, 100).map(summary);
      return { folder: str(args, "folder"), total: messages.length, page: 0, pageSize: 100, uidValidity: MOCK_UID_VALIDITY, messages } satisfies MessagePage;
    }
    case "list_trusted_senders":
      return [...trusted];
    case "trust_sender": {
      const email = str(args, "email").trim().toLowerCase();
      if (!/^[^@\s]+@[^@\s]+$/.test(email)) throw appError("invalid", "Enter a valid email address", "email_invalid");
      if (!trusted.includes(email)) trusted.push(email);
      trusted.sort();
      return null;
    }
    case "untrust_senders": {
      // All or none: nothing is removed when one entry is not a valid address.
      const emails = ((args.emails as string[] | undefined) ?? []).map((e) => e.trim().toLowerCase());
      if (emails.some((e) => !/^[^@\s]+@[^@\s]+$/.test(e))) throw appError("invalid", "Enter a valid email address", "email_invalid");
      for (const email of emails) {
        const i = trusted.indexOf(email);
        if (i >= 0) trusted.splice(i, 1);
      }
      return null;
    }
    case "get_list_authenticity_marker":
      return listAuthenticityMarker;
    case "set_list_authenticity_marker":
      listAuthenticityMarker = Boolean(args.enabled);
      return null;
    case "get_message":
    case "get_print_message": {
      const ref = args.message as MessageRef;
      checkRef(ref);
      const m = folderMessages(ref.accountId, ref.folder).find((x) => x.uid === ref.uid);
      if (!m) throw appError("not_found", "Message not found");
      const wasSeen = m.seen;
      if (command === "get_message") m.seen = true;
      const hasRemote = /<img\b[^>]*\bsrc="https?:/i.test(m.html);
      // Like the backend: never in Junk, even for trusted senders.
      const inJunk = resolvedFolders(ref.accountId).some((f) => f.path === ref.folder && f.role === "junk");
      const allow = command === "get_message" && !inJunk && (args.allowRemoteImages === true || trusted.includes(m.from[0]?.email.toLowerCase() ?? ""));
      const html = hasRemote && !allow ? m.html.replace(/<img\b[^>]*\bsrc="https?:[^>]*>/gi, "") : m.html;
      return {
        accountId: ref.accountId,
        uidValidity: ref.uidValidity,
        uid: m.uid,
        folder: ref.folder,
        subject: m.subject,
        from: m.from,
        to: m.to,
        cc: m.cc,
        replyTo: [],
        date: m.date,
        messageId: m.messageId,
        references: [],
        html,
        text: m.text,
        remoteImages: !hasRemote ? "none" : allow ? "shown" : "blocked",
        trackersBlocked: 0,
        seen: wasSeen,
        flagged: m.flagged,
        senderState:
          command === "get_print_message" || inJunk
            ? { kind: "unknown" }
            : (m.senderState ??
                (m.senderVerified && m.from[0]?.email.includes("@")
                  ? { kind: "verified", domain: m.from[0].email.split("@")[1] }
                  : { kind: "unknown" })),
        attachments:
          m.uid % 4 === 0
            ? [
                { index: 0, filename: "report-q3.pdf", contentType: "application/pdf", size: 248_113 },
                { index: 1, filename: "chart.png", contentType: "image/png", size: 51_200 },
              ]
            : [],
      } satisfies MessageDetail;
    }
    case "set_flag": {
      const refs = refsOf(args);
      const list = folderMessages(refs[0].accountId, refs[0].folder);
      const uids = refs.map((r) => r.uid);
      for (const m of list) {
        if (!uids.includes(m.uid)) continue;
        if (args.flag === "seen") m.seen = Boolean(args.enabled);
        if (args.flag === "flagged") m.flagged = Boolean(args.enabled);
        if (args.flag === "answered") m.answered = Boolean(args.enabled);
      }
      return null;
    }
    case "move_across_accounts": {
      const refs = refsOf(args);
      const sourceAccount = refs[0].accountId;
      const sourceFolder = refs[0].folder;
      const targetAccount = str(args, "targetAccountId");
      const targetFolder = str(args, "targetFolder");
      const list = folderMessages(sourceAccount, sourceFolder);
      const uids = refs.map((r) => r.uid);
      const moved = list.filter((m) => uids.includes(m.uid));
      store.set(`${sourceAccount}|${sourceFolder}`, list.filter((m) => !uids.includes(m.uid)));
      const copies = moved.map((m) => ({ ...m, accountId: targetAccount, folder: targetFolder, uid: nextUid++ }));
      folderMessages(targetAccount, targetFolder).push(...copies);
      const undo = recordMockUndo(sourceAccount, sourceFolder, targetAccount, targetFolder, copies.map((m) => m.uid));
      return uids.map((uid) => ({ uid, status: "moved", ...(undo !== null ? { undo } : {}) }));
    }
    case "move_messages":
    case "delete_messages": {
      const refs = refsOf(args);
      const accountId = refs[0].accountId;
      const folder = refs[0].folder;
      const trashPath = resolvedFolders(accountId).find((f) => f.role === "trash")?.path ?? null;
      // Like the backend: with no known Trash nothing is deleted or hidden.
      if (command === "delete_messages" && !trashPath) throw appError("special_folder_missing", "No Trash folder", "trash");
      if (command === "delete_messages" && folder === trashPath && args.allowPermanent !== true) throw appError("confirm_permanent_delete", "Permanent delete needs confirmation");
      const outcome = command === "delete_messages" ? (folder === trashPath ? "deleted" : "trashed") : null;
      const target = command === "delete_messages" ? (trashPath as string) : str(args, "target");
      const list = folderMessages(accountId, folder);
      const uids = refs.map((r) => r.uid);
      const moved = list.filter((m) => uids.includes(m.uid));
      store.set(
        `${accountId}|${folder}`,
        list.filter((m) => !uids.includes(m.uid)),
      );
      let undo: number | null = null;
      if (folder !== target || command === "move_messages") {
        if (folder !== trashPath || command === "move_messages") {
          const copies = moved.map((m) => ({ ...m, uid: nextUid++ }));
          folderMessages(accountId, target).push(...copies);
          if (folder !== target) {
            undo = recordMockUndo(accountId, folder, accountId, target, copies.map((m) => m.uid));
          }
        }
      }
      if (command === "delete_messages") {
        return outcome === "trashed" && undo !== null ? { outcome, undo } : { outcome };
      }
      return undo;
    }
    case "report_spam": {
      const refs = refsOf(args);
      const accountId = refs[0].accountId;
      const folder = refs[0].folder;
      const spam = args.spam === true;
      const junkPath = resolvedFolders(accountId).find((f) => f.role === "junk")?.path ?? null;
      if (spam && !junkPath) throw appError("special_folder_missing", "No Junk folder", "junk");
      const target = spam ? (junkPath as string) : "INBOX";
      const list = folderMessages(accountId, folder);
      const uids = refs.map((r) => r.uid);
      const moved = list.filter((m) => uids.includes(m.uid));
      store.set(`${accountId}|${folder}`, list.filter((m) => !uids.includes(m.uid)));
      const copies = moved.map((m) => ({ ...m, seen: spam ? true : m.seen, uid: nextUid++ }));
      folderMessages(accountId, target).push(...copies);
      return recordMockUndo(accountId, folder, accountId, target, copies.map((m) => m.uid));
    }
    case "undo_move": {
      const groupId = Number(args.groupId);
      const idx = mockUndoGroups.findIndex((g) => g.id === groupId);
      if (idx < 0) return { restored: 0, skipped: 0 } satisfies UndoOutcome;
      const [group] = mockUndoGroups.splice(idx, 1);
      const destList = folderMessages(group.destAccountId, group.destFolder);
      const wanted = new Set(group.destUids);
      const present = destList.filter((m) => wanted.has(m.uid));
      store.set(
        `${group.destAccountId}|${group.destFolder}`,
        destList.filter((m) => !wanted.has(m.uid)),
      );
      folderMessages(group.sourceAccountId, group.sourceFolder).push(
        ...present.map((m) => ({ ...m, uid: nextUid++ })),
      );
      return {
        restored: present.length,
        skipped: group.destUids.length - present.length,
      } satisfies UndoOutcome;
    }
    case "send_message": {
      const message = args.message as OutgoingMessage;
      const available = identityAccount(message.accountId);
      if (message.identityId && !available.some((identity) => identity.id === message.identityId)) throw appError("not_found", "Identity not found", "identity");
      if (!message.to.length) throw appError("invalid", "At least one recipient is required", "recipient_required");
      removeDraft(message.accountId, message.draft);
      // Like the backend: a reply stores \Answered on the message it answers, bound to its generation.
      let answered: SendResult["answered"] = "none";
      if (message.source) {
        checkRef(message.source);
        const original = folderMessages(message.source.accountId, message.source.folder).find((m) => m.uid === message.source?.uid);
        if (original) original.answered = true;
        answered = original ? "stored" : "failed";
      }
      return { answered } satisfies SendResult;
    }
    case "send_imip_reply": {
      const input = args.input as ImipReplyInput;
      if (!input.organizerEmail?.trim() || !input.organizerEmail.includes("@")) {
        throw appError("invalid", "Invalid organizer address", "recipient_invalid");
      }
      let answered: SendResult["answered"] = "none";
      if (input.source) {
        checkRef(input.source);
        const original = folderMessages(input.source.accountId, input.source.folder).find((m) => m.uid === input.source?.uid);
        if (original) original.answered = true;
        answered = original ? "stored" : "failed";
      }
      return { answered } satisfies SendResult;
    }
    case "save_draft": {
      const message = args.message as OutgoingMessage;
      const previous = (args.previous as DraftRef | null) ?? null;
      const available = identityAccount(message.accountId);
      if (message.identityId && !available.some((identity) => identity.id === message.identityId)) throw appError("not_found", "Identity not found", "identity");
      const uid = nextUid++;
      const html = message.html ?? "";
      // Append first; the previous draft goes only after the new one exists.
      folderMessages(message.accountId, "Drafts").push({
        uid,
        subject: message.subject,
        from: [{ name: accounts.find((a) => a.id === message.accountId)?.displayName ?? null, email: accounts.find((a) => a.id === message.accountId)?.email ?? "" }],
        to: mockAddresses(message.to),
        cc: mockAddresses(message.cc),
        date: new Date().toISOString(),
        seen: true,
        flagged: false,
        answered: false,
        hasAttachments: false,
        senderVerified: false,
        size: html.length,
        messageId: `<mock-draft-${uid}@example.com>`,
        text: message.body,
        html,
      });
      draftExtras.set(uid, { bcc: mockAddresses(message.bcc), identityId: message.identityId ?? null, inReplyTo: message.inReplyTo });
      const previousRemoved = removeDraft(message.accountId, previous);
      return {
        draft: { accountId: message.accountId, folder: "Drafts", uid, uidValidity: MOCK_UID_VALIDITY },
        previousRemoved,
      } satisfies DraftSaved;
    }
    case "get_draft": {
      const draftRef = args.draft as DraftRef;
      checkRef(draftRef);
      const accountId = draftRef.accountId;
      const m = folderMessages(accountId, "Drafts").find((x) => x.uid === draftRef.uid);
      if (!m) throw appError("not_found", "Message no longer exists");
      const extra = draftExtras.get(m.uid);
      // Same consent as the reader: remote images only when approved.
      const hasRemote = /<img\b[^>]*\bsrc="https?:/i.test(m.html);
      const allow = args.allowRemoteImages === true;
      const html = hasRemote && !allow ? m.html.replace(/<img\b[^>]*\bsrc="https?:[^>]*>/gi, "") : m.html;
      return {
        draft: { accountId, folder: "Drafts", uid: m.uid, uidValidity: MOCK_UID_VALIDITY },
        message: {
          ...refOf(accountId, "Drafts", m.uid),
          subject: m.subject, from: m.from, to: m.to, cc: m.cc, replyTo: [], date: m.date,
          messageId: m.messageId, references: [], html, text: m.text, attachments: [],
          remoteImages: !hasRemote ? "none" : allow ? "shown" : "blocked",
          trackersBlocked: 0,
          seen: m.seen, flagged: m.flagged, senderState: { kind: "unknown" },
        },
        bcc: extra?.bcc ?? [],
        inReplyTo: extra?.inReplyTo ?? null,
        identityId: extra?.identityId ?? null,
      } satisfies DraftDetail;
    }
    case "delete_draft": {
      const ref = args.draft as DraftRef;
      checkRef(ref);
      return removeDraft(ref.accountId, ref);
    }
    case "pick_attachments":
      return [{ path: "C:\\Users\\demo\\Documents\\notes.txt", name: "notes.txt", size: 1_234 }];
    case "describe_attachments":
      return (args.paths as string[]).map((path) => ({
        path,
        name: path.split(/[\\/]/).pop() ?? path,
        size: 2_048,
      }));
    case "list_identities":
      return structuredClone(identityAccount(str(args, "accountId")));
    case "save_identity": {
      const accountId = str(args, "accountId");
      const list = identityAccount(accountId);
      const input = args.identity as Identity;
      const displayName = input.displayName.trim();
      const email = input.email.trim();
      const replyTo = input.replyTo?.trim() || null;
      const valid = (value: string) => /^[^@\s<>]+@[^@\s<>]+$/.test(value) && !/[\x00-\x1f\x7f]/.test(value);
      if (/[\x00-\x1f\x7f]/.test(displayName) || displayName.length > 320) throw appError("invalid", "Invalid identity display name", "identity_name");
      if (!valid(email)) throw appError("invalid", "Invalid identity sender address", "identity_address");
      if (replyTo && !valid(replyTo)) throw appError("invalid", "Invalid identity reply-to address", "identity_reply_to");
      const saved = { id: input.id || `mock-identity-${++nextIdentity}`, displayName, email, replyTo };
      if (input.id) {
        const index = list.findIndex((i) => i.id === input.id);
        if (index < 0) throw appError("not_found", "Identity not found", "identity");
        list[index] = saved;
      } else list.push(saved);
      identities.set(accountId, list);
      return { ...saved };
    }
    case "delete_identity": {
      const accountId = str(args, "accountId");
      const list = identityAccount(accountId);
      const index = list.findIndex((i) => i.id === args.id);
      if (index < 0) throw appError("not_found", "Identity not found", "identity");
      list.splice(index, 1);
      return null;
    }
    case "list_rules":
      return { rules: structuredClone(ruleAccount(str(args, "accountId"))), invalid: [] };
    case "save_rule": {
      const rule = normalizeRule(args.rule as Rule);
      const list = ruleAccount(rule.accountId);
      if (!rule.id) {
        const created = { ...rule, id: `mock-rule-${++nextRule}` };
        rules.set(rule.accountId, [...list, created]);
        return structuredClone(created);
      }
      const index = list.findIndex((r) => r.id === rule.id);
      if (index < 0) throw appError("invalid", "Rule not found", "rule_not_found");
      list[index] = rule;
      return structuredClone(rule);
    }
    case "delete_rule": {
      const accountId = str(args, "accountId");
      const list = ruleAccount(accountId);
      if (!list.some((r) => r.id === args.id)) throw appError("invalid", "Rule not found", "rule_not_found");
      rules.set(accountId, list.filter((r) => r.id !== args.id));
      return null;
    }
    case "reorder_rules": {
      const accountId = str(args, "accountId");
      const list = ruleAccount(accountId);
      const ids = args.ids as string[];
      if (new Set(ids).size !== ids.length || ids.length !== list.length || ids.some((id) => !list.some((r) => r.id === id))) {
        throw appError("invalid", "The new order must list every rule once", "rule_order");
      }
      const ordered = ids.map((id) => list.find((r) => r.id === id)!);
      rules.set(accountId, ordered);
      return structuredClone(ordered);
    }
    case "apply_rule_now": {
      const rule = [...rules.values()].flat().find((r) => r.id === args.ruleId);
      if (!rule) throw appError("invalid", "Rule not found", "rule_not_found");
      const inbox = folderMessages(rule.accountId, "INBOX");
      const hits = inbox.filter((m) => ruleMatches(rule, m));
      const move = rule.actions.find((a) => a.type === "move" || a.type === "junk");
      const target = move?.type === "move" ? move.folder : move?.type === "junk" ? "Junk" : null;
      for (const m of hits) {
        if (rule.actions.some((a) => a.type === "markRead")) m.seen = true;
        if (rule.actions.some((a) => a.type === "flag")) m.flagged = true;
      }
      if (target && target !== "INBOX") {
        store.set(`${rule.accountId}|INBOX`, inbox.filter((m) => !hits.includes(m)));
        folderMessages(rule.accountId, target).push(...hits.map((m) => ({ ...m, uid: nextUid++ })));
      }
      return { matched: hits.length, moved: target && target !== "INBOX" ? hits.length : 0, markedDeleted: 0, errors: [] };
    }
    case "list_signatures":
      return structuredClone(signatureData);
    case "save_signature": {
      const input = args.signature as Signature;
      if (!input.name.trim()) throw appError("invalid", "Signature name is required", "signature_name_required");
      if (!input.id) {
        const created = { ...input, id: `sig-${Date.now()}`, name: input.name.trim() };
        signatureData.signatures.push(created);
        return { ...created, imageFailures: [], replacements: [] };
      }
      const existing = signatureData.signatures.find((s) => s.id === input.id);
      if (!existing) throw appError("invalid", "Signature not found", "signature_not_found");
      Object.assign(existing, { name: input.name.trim(), html: input.html });
      return { ...existing, imageFailures: [], replacements: [] };
    }
    case "pick_signature_image":
    case "pick_inline_image":
      return { src: "data:image/png;base64,iVBORw0KGgo=", width: 120, height: 40, name: "logo.png" };
    case "prepare_inline_image": {
      const raw = (args.bytes as number[] | undefined) ?? [];
      if (raw.length > 10 * 1024 * 1024) throw appError("invalid", "image is over 10 MB", "image_too_big");
      const b = new Uint8Array(raw);
      let mime = "";
      if (b.length >= 8 && b[0] === 0x89 && b[1] === 0x50 && b[2] === 0x4e && b[3] === 0x47) mime = "image/png";
      else if (b.length >= 3 && b[0] === 0xff && b[1] === 0xd8 && b[2] === 0xff) mime = "image/jpeg";
      else if (b.length >= 6 && b[0] === 0x47 && b[1] === 0x49 && b[2] === 0x46 && b[3] === 0x38) mime = "image/gif";
      else if (b.length >= 12 && b[0] === 0x52 && b[1] === 0x49 && b[2] === 0x46 && b[3] === 0x46 && b[8] === 0x57 && b[9] === 0x45 && b[10] === 0x42 && b[11] === 0x50) mime = "image/png";
      if (!mime) throw appError("invalid", "not a PNG, JPEG, GIF or WebP image", "image_unsupported");
      let bin = "";
      for (let i = 0; i < b.length; i++) bin += String.fromCharCode(b[i]);
      // Like the backend, report the real size (PNG header); other formats keep a fixed preview size.
      const png = mime === "image/png" && b.length >= 24 && b[12] === 0x49 && b[13] === 0x48 && b[14] === 0x44 && b[15] === 0x52;
      const dim = (o: number) => ((b[o] << 24) | (b[o + 1] << 16) | (b[o + 2] << 8) | b[o + 3]) >>> 0;
      const width = png ? dim(16) : 120;
      const height = png ? dim(20) : 40;
      return { src: `data:${mime};base64,${btoa(bin)}`, width, height, name: str(args, "name") || "image.png" };
    }
    case "optimize_signatures":
      return { updated: 0, embedded: 0, optimized: 0, failed: [] };
    case "delete_signature": {
      signatureData.signatures = signatureData.signatures.filter((s) => s.id !== args.id);
      for (const [account, id] of Object.entries(signatureData.defaults)) {
        if (id === args.id) delete signatureData.defaults[account];
      }
      for (const [account, id] of Object.entries(signatureData.replyDefaults)) {
        if (id === args.id) delete signatureData.replyDefaults[account];
      }
      return null;
    }
    case "set_default_signature": {
      const accountId = str(args, "accountId");
      const kind = args.kind ?? "both";
      for (const [which, map] of [["new", signatureData.defaults], ["reply", signatureData.replyDefaults]] as const) {
        if (kind !== "both" && kind !== which) continue;
        if (args.signatureId) map[accountId] = str(args, "signatureId");
        else delete map[accountId];
      }
      return null;
    }
    case "export_message":
      // A browser preview has no native save dialog or original server bytes.
      // Treat the unavailable dialog like cancellation rather than claiming a save.
      return null;
    case "open_attachment":
      return null;
    case "save_attachment":
      return `C:\\Users\\demo\\Downloads\\attachment-${String(args.index)}`;
    case "save_inline_image": {
      const name = typeof args.suggestedName === "string" && args.suggestedName.trim() ? args.suggestedName.trim() : "image.png";
      return `C:\\Users\\demo\\Downloads\\${name}`;
    }
    case "load_address_book":
      return {
        contacts: structuredClone(bookContacts),
        groups: structuredClone(bookGroups),
        frequency: Object.fromEntries(bookFrequency),
      };
    case "save_contact":
      return savePreviewContact(args.contact as Contact, (args.photo ?? null) as PhotoInput | null);
    case "delete_contacts": {
      const ids = args.ids as string[];
      for (const id of ids) bookPhotos.delete(id);
      bookContacts.splice(0, bookContacts.length, ...bookContacts.filter((c) => !ids.includes(c.id)));
      for (const group of bookGroups) group.members = group.members.filter((m) => !ids.includes(m));
      relinkBook();
      return null;
    }
    case "save_group":
      return savePreviewGroup(args.group as Group);
    case "delete_group": {
      const index = bookGroups.findIndex((g) => g.id === str(args, "id"));
      if (index >= 0) bookGroups.splice(index, 1);
      relinkBook();
      return null;
    }
    case "get_contact_photo":
      return bookPhotos.get(str(args, "id")) ?? null;
    case "pick_contact_photo":
      // The preview has no file dialog; the editor shows the cancelled case.
      return null;
    case "record_sent": {
      // Counts only while the setting is on; each address once per message.
      if (!bookSettings.countRecipients) return null;
      const now = new Date().toISOString();
      const keys = new Set((args.addresses as string[]).map((a) => a.trim().toLowerCase()).filter((a) => previewEmail(a)));
      for (const key of keys) bookFrequency.set(key, { sent: (bookFrequency.get(key)?.sent ?? 0) + 1, last: now });
      return null;
    }
    case "get_contact_settings":
      return { ...bookSettings };
    case "set_contact_settings": {
      const next = args.settings as ContactSettings;
      if (bookSettings.countRecipients && !next.countRecipients) bookFrequency.clear();
      bookSettings = { addOnReply: next.addOnReply, countRecipients: next.countRecipients, defaultCountry: next.defaultCountry };
      return null;
    }
    case "export_contacts":
      // A browser preview has no native save dialog: treat it as cancelled, like export_message.
      return null;
    case "start_import":
      // No file dialog in the preview: a sample file shows the wizard's steps and rows.
      return sampleImport();
    case "commit_import":
      return commitSampleImport(args);
    case "cancel_import":
      sampleImportRows = [];
      return null;
    case "open_contacts_window":
      // The preview has no second window: the contacts route opens in a tab.
      if (typeof window !== "undefined" && typeof window.open === "function") window.open("/contacts", "_blank", "noopener");
      return "contacts";
    case "erase_contacts":
      bookContacts.splice(0, bookContacts.length);
      bookGroups.splice(0, bookGroups.length);
      bookPhotos.clear();
      bookFrequency.clear();
      return null;
    case "unsubscribe_one_click": {
      const ref = args.message as MessageRef;
      checkRef(ref);
      const found = folderMessages(ref.accountId, ref.folder).find((m) => m.uid === ref.uid);
      if (!found) throw appError("not_found", "Message not found", "message");
      if (ref.folder === "Junk") throw appError("refused", "One-click unsubscribe is not allowed for messages in Junk");
      if (!found.senderVerified) throw appError("refused", "One-click unsubscribe requires a verified sender");
      return "unsub.example.com";
    }
    case "list_subscriptions": {
      if (!headerCacheEnabled) return { groups: [], indexEnabled: false };
      const filterId = (args.accountId as string | null | undefined) ?? null;
      const targetAccounts = filterId ? accounts.filter((a) => a.id === filterId) : accounts;
      const groups: Array<{
        key: string;
        accountId: string;
        name: string;
        senderEmail: string;
        listId?: string;
        messageCount: number;
        latestDate?: string;
        sampleMessage: MessageRef;
        unsubscribe?: {
          httpsUrl?: string;
          httpsHost?: string;
          mailto?: { to: string[]; cc: string[]; bcc: string[]; subject: string; body: string };
          oneClick: boolean;
          oneClickAllowed: boolean;
        };
        blocked: boolean;
      }> = [];
      for (const acc of targetAccounts) {
        const blockedSet = new Set(
          ruleAccount(acc.id)
            .filter((r) => r.enabled && r.actions.some((a) => a.type === "junk"))
            .flatMap((r) => r.conditions.filter((c) => c.field === "fromAddress").map((c) => c.value.trim().toLowerCase())),
        );
        const byKey = new Map<string, (typeof groups)[number]>();
        for (const folder of ["INBOX"]) {
          for (const msg of folderMessages(acc.id, folder)) {
            if (!msg.listId && !msg.listUnsubscribe) continue;
            const from = msg.from[0];
            if (!from?.email) continue;
            const email = from.email.trim().toLowerCase();
            const key = msg.listId ? `${acc.id}::list:${msg.listId.toLowerCase()}` : `${acc.id}::from:${email}`;
            const sampleMessage: MessageRef = { accountId: acc.id, folder, uidValidity: MOCK_UID_VALIDITY, uid: msg.uid };
            const existing = byKey.get(key);
            if (existing) {
              existing.messageCount += 1;
              if ((msg.date ?? "") > (existing.latestDate ?? "")) {
                existing.latestDate = msg.date ?? undefined;
                existing.sampleMessage = sampleMessage;
              }
            } else {
              byKey.set(key, {
                key,
                accountId: acc.id,
                name: from.name?.trim() || email,
                senderEmail: email,
                ...(msg.listId ? { listId: msg.listId } : {}),
                messageCount: 1,
                ...(msg.date ? { latestDate: msg.date } : {}),
                sampleMessage,
                ...(msg.listUnsubscribe
                  ? {
                      unsubscribe: {
                        httpsUrl: "https://unsub.example.com/optout",
                        httpsHost: "unsub.example.com",
                        oneClick: !!msg.listUnsubscribeOneClick,
                        oneClickAllowed: !!msg.listUnsubscribeOneClick && !!msg.senderVerified,
                      },
                    }
                  : {}),
                blocked: blockedSet.has(email),
              });
            }
          }
        }
        groups.push(...byKey.values());
      }
      groups.sort((a, b) => b.messageCount - a.messageCount || (b.latestDate ?? "").localeCompare(a.latestDate ?? ""));
      return { groups, indexEnabled: true };
    }
    case "block_sender": {
      const accountId = str(args, "accountId");
      const email = str(args, "senderEmail").trim().toLowerCase();
      if (!email || !email.includes("@")) throw appError("invalid", "Enter a valid sender email address", "rule_condition_value");
      const list = ruleAccount(accountId);
      const existing = list.find(
        (r) =>
          r.actions.some((a) => a.type === "junk") &&
          ((r.match === "all" && r.conditions.length === 1 && r.conditions[0].field === "fromAddress" && r.conditions[0].value.trim().toLowerCase() === email) ||
            (r.match === "any" && r.conditions.some((c) => c.field === "fromAddress" && c.value.trim().toLowerCase() === email))),
      );
      if (existing) {
        existing.enabled = true;
        return { rule: structuredClone(existing), created: false };
      }
      const created: Rule = {
        id: `mock-rule-${++nextRule}`,
        accountId,
        enabled: true,
        name: `Block ${email}`,
        conditions: [{ field: "fromAddress", op: "equals", value: email }],
        match: "all",
        actions: [{ type: "junk" }],
        stopProcessing: true,
      };
      rules.set(accountId, [...list, created]);
      return { rule: structuredClone(created), created: true };
    }
    case "sweep_sender_preview": {
      const accountId = str(args, "accountId");
      const email = str(args, "senderEmail").trim().toLowerCase();
      const folder = (args.folderPath as string | null | undefined) ?? null;
      const folderList = folder ? [folder] : ["INBOX"];
      const matched: Array<{ date: string; ref: MessageRef }> = [];
      for (const f of folderList) {
        for (const msg of folderMessages(accountId, f)) {
          if (msg.from.some((a) => a.email.trim().toLowerCase() === email)) {
            matched.push({ date: msg.date ?? "", ref: { accountId, folder: f, uidValidity: MOCK_UID_VALIDITY, uid: msg.uid } });
          }
        }
      }
      matched.sort((a, b) => b.date.localeCompare(a.date) || b.ref.uid - a.ref.uid);
      const messages = matched.map((m) => m.ref);
      return { accountId, senderEmail: email, totalCount: messages.length, messages, complete: true };
    }
    case "sweep_sender_execute": {
      const accountId = str(args, "accountId");
      const messages = args.messages as MessageRef[];
      const action = args.action as { kind: "delete" } | { kind: "move"; targetFolder: string };
      const keepLatest = Boolean(args.keepLatest);
      const keptLatest = keepLatest && messages.length > 0;
      const targets = keepLatest ? messages.slice(1) : messages;
      let affected = 0;
      for (const ref of targets) {
        checkRef(ref);
        const list = folderMessages(accountId, ref.folder);
        const idx = list.findIndex((m) => m.uid === ref.uid);
        if (idx < 0) continue;
        const [removed] = list.splice(idx, 1);
        if (action.kind === "delete") {
          if (ref.folder !== "Trash") {
            folderMessages(accountId, "Trash").unshift(removed);
          }
        } else if (action.targetFolder !== ref.folder) {
          folderMessages(accountId, action.targetFolder).unshift(removed);
        }
        affected += 1;
      }
      return { affected, keptLatest };
    }
    default:
      throw appError("invalid", `Unknown command: ${command}`);
  }
}

/** Preview-only mock update version via `?mockUpdate=1.7.0` (never used in Tauri builds). */
export function mockUpdateVersion(): string | null {
  if (typeof window === "undefined") return null;
  const value = new URLSearchParams(window.location.search).get("mockUpdate")?.trim();
  return value ? value : null;
}
