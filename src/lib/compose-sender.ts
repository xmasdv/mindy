// The "From" field: the account and, when it has several, its sender identity in one list.
import type { Account, Identity } from "./types";

export interface SenderOption {
  value: string;
  label: string;
}

const SEP = "\u0000";

export function senderValue(accountId: string, identityId: string): string {
  return `${accountId}${SEP}${identityId}`;
}

export function parseSender(value: string): { accountId: string; identityId: string } {
  const [accountId, identityId = ""] = value.split(SEP);
  return { accountId, identityId };
}

const named = (displayName: string, email: string) => (displayName ? `${displayName} <${email}>` : email);

/** The "From" row is needed when there is a choice: several accounts or several identities. */
export function showSender(accounts: Pick<Account, "id">[], identities: Identity[]): boolean {
  return accounts.length > 1 || identities.length > 0;
}

/**
 * Options of the combined "From" list. The current account offers its default
 * sender plus its extra identities; other accounts (new messages only) offer
 * their default sender.
 */
export function senderOptions(
  accounts: Pick<Account, "id" | "email" | "displayName">[],
  current: string,
  identities: Identity[],
  allowOtherAccounts: boolean,
): SenderOption[] {
  const options: SenderOption[] = [];
  for (const account of accounts) {
    if (account.id !== current && !allowOtherAccounts) continue;
    options.push({ value: senderValue(account.id, ""), label: named(account.displayName, account.email) });
    if (account.id === current) {
      for (const identity of identities) options.push({ value: senderValue(account.id, identity.id), label: named(identity.displayName, identity.email) });
    }
  }
  return options;
}
