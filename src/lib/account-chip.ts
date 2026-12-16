// Short label for the account chip shown on message rows in unified views.
import type { Account } from "./types";

type ChipAccount = Pick<Account, "id" | "displayName" | "email">;

const norm = (s: string) => s.trim().toLowerCase();

function localPart(email: string): string {
  return email.split("@")[0].trim();
}

/**
 * Label for an account: the name the owner gave it whenever it is set and unique among
 * `all`; else the email's local part when unique; else the domain when unique; else the
 * full address.
 */
export function accountChipLabel(account: ChipAccount, all: readonly ChipAccount[]): string {
  const others = all.filter((a) => a.id !== account.id);
  const name = account.displayName.trim();
  // The name the owner gave the account always wins (the chip truncates it visually); only two
  // accounts with the same name fall back to their addresses to tell them apart.
  if (name && !others.some((a) => norm(a.displayName) === norm(name))) return name;
  const email = account.email.trim();
  const local = localPart(email);
  if (local && !others.some((a) => norm(localPart(a.email)) === norm(local))) return local;
  const domain = email.includes("@") ? email.slice(email.indexOf("@") + 1) : "";
  if (domain && !others.some((a) => norm(a.email.slice(a.email.indexOf("@") + 1)) === norm(domain))) return domain;
  return email || name;
}
