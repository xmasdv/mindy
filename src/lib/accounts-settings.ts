// Pure helpers for Settings → Cuentas: edit form, validation and display text.
import { tr } from "./locale.svelte";
import type { Account, AccountUpdateInput, Security } from "./types";

export interface AccountEditForm {
  id: string;
  displayName: string;
  username: string;
  /** Always starts empty: stored passwords are never shown. Blank keeps the current one. */
  password: string;
  imapHost: string;
  imapPort: number;
  imapSecurity: Security;
  smtpHost: string;
  smtpPort: number;
  smtpSecurity: Security;
}

export const isOAuth = (account: Pick<Account, "auth">): boolean =>
  account.auth === "google-oauth" || account.auth === "microsoft-oauth";

export function formFromAccount(account: Account): AccountEditForm {
  return {
    id: account.id,
    displayName: account.displayName,
    username: account.username,
    password: "",
    imapHost: account.imap.host,
    imapPort: account.imap.port,
    imapSecurity: account.imap.security,
    smtpHost: account.smtp.host,
    smtpPort: account.smtp.port,
    smtpSecurity: account.smtp.security,
  };
}

const validPort = (port: number) => Number.isInteger(port) && port >= 1 && port <= 65535;

/** True when the IMAP or SMTP host differs from the saved one (ignoring case): the password must then be typed again. */
export function hostChanged(account: Account, form: AccountEditForm): boolean {
  const same = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();
  return !same(account.imap.host, form.imapHost) || !same(account.smtp.host, form.smtpHost);
}

/** Whether the password field is required: a password account whose server host changed. */
export function passwordRequired(account: Account, form: AccountEditForm): boolean {
  return !isOAuth(account) && hostChanged(account, form);
}

/**
 * Field errors keyed by field name; empty when the form can be saved. OAuth accounts only need a name.
 * Pass `account` to also require the password when a server host changed (enforced by the backend too).
 */
export function editErrors(form: AccountEditForm, oauth: boolean, account?: Account): Record<string, string> {
  const e: Record<string, string> = {};
  if (!form.displayName.trim()) e.displayName = tr("Enter a name.", "Ingresa un nombre.");
  if (oauth) return e;
  if (!form.username.trim()) e.username = tr("Enter the username.", "Ingresa el nombre de usuario.");
  if (!form.imapHost.trim()) e.imapHost = tr("Enter the IMAP server.", "Ingresa el servidor IMAP.");
  if (!form.smtpHost.trim()) e.smtpHost = tr("Enter the SMTP server.", "Ingresa el servidor SMTP.");
  if (!validPort(form.imapPort)) e.imapPort = tr("Port must be 1–65535.", "El puerto debe estar entre 1 y 65535.");
  if (!validPort(form.smtpPort)) e.smtpPort = tr("Port must be 1–65535.", "El puerto debe estar entre 1 y 65535.");
  if (account && passwordRequired(account, form) && form.password === "") {
    e.password = tr("Enter the password again to use a different server.", "Ingresa de nuevo la contraseña para usar otro servidor.");
  }
  return e;
}

/** Payload for update_account; a blank password is sent as null (keep the stored one). */
export function toUpdate(form: AccountEditForm): AccountUpdateInput {
  return {
    id: form.id,
    displayName: form.displayName.trim(),
    username: form.username.trim(),
    password: form.password === "" ? null : form.password,
    imap: { host: form.imapHost.trim(), port: form.imapPort, security: form.imapSecurity },
    smtp: { host: form.smtpHost.trim(), port: form.smtpPort, security: form.smtpSecurity },
  };
}

/** True when saving will test the connection first (anything a login depends on changed). Name-only edits do not. */
export function needsConnectionTest(account: Account, form: AccountEditForm): boolean {
  if (isOAuth(account)) return false;
  const u = toUpdate(form);
  return (
    u.password !== null ||
    u.username !== account.username ||
    u.imap.host !== account.imap.host ||
    u.imap.port !== account.imap.port ||
    u.imap.security !== account.imap.security ||
    u.smtp.host !== account.smtp.host ||
    u.smtp.port !== account.smtp.port ||
    u.smtp.security !== account.smtp.security
  );
}

/** True when the SMTP server is probed too: its host, port, security, the username or the password changed. */
export function needsSmtpTest(account: Account, form: AccountEditForm): boolean {
  if (isOAuth(account)) return false;
  const u = toUpdate(form);
  return u.password !== null || u.username !== account.username || u.smtp.host !== account.smtp.host || u.smtp.port !== account.smtp.port || u.smtp.security !== account.smtp.security;
}

/** Provider/host line of an account card. */
export function providerLine(account: Account): string {
  if (account.auth === "google-oauth") return tr("Google · sign-in with Google", "Google · inicio de sesión con Google");
  if (account.auth === "microsoft-oauth") return tr("Microsoft · sign-in with Microsoft", "Microsoft · inicio de sesión con Microsoft");
  return account.imap.host;
}

/** Accounts in the order of `ids`; unknown ids are skipped, accounts not listed keep their relative order at the end. */
export function inOrder(accounts: Account[], ids: string[]): Account[] {
  const byId = new Map(accounts.map((a) => [a.id, a]));
  const listed = ids.flatMap((id) => (byId.has(id) ? [byId.get(id)!] : []));
  const seen = new Set(listed.map((a) => a.id));
  return [...listed, ...accounts.filter((a) => !seen.has(a.id))];
}
