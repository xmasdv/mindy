// Short label for the account chip shown on message rows in unified views.
import type { Account } from "./types";

const MAX_LABEL = 14;

type ChipAccount = Pick<Account, "id" | "displayName" | "email">;

const norm = (s: string) => s.trim().toLowerCase();

function localPart(email: string): string {
  return email.split("@")[0].trim();
}

/**
 * Most distinguishing short label for an account: the display name when it is set,
 * short and unique among `all`; else the email's local part when unique; else the
 * domain when unique; else the full address.
 */
export function accountChipLabel(account: ChipAccount, all: readonly ChipAccount[]): string {
  const others = all.filter((a) => a.id !== account.id);
  const name = account.displayName.trim();
  if (name && name.length <= MAX_LABEL && !others.some((a) => norm(a.displayName) === norm(name))) return name;
  const email = account.email.trim();
  const local = localPart(email);
  if (local && !others.some((a) => norm(localPart(a.email)) === norm(local))) return local;
  const domain = email.includes("@") ? email.slice(email.indexOf("@") + 1) : "";
  if (domain && !others.some((a) => norm(a.email.slice(a.email.indexOf("@") + 1)) === norm(domain))) return domain;
  return email || name;
}
