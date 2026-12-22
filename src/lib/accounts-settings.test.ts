import { describe, expect, it } from "vitest";
import { editErrors, formFromAccount, hostChanged, inOrder, isOAuth, needsConnectionTest, needsSmtpTest, passwordRequired, providerLine, showsSignInAgain, toUpdate } from "./accounts-settings";
import { setLocale } from "./locale.svelte";
import { dropIds, reorderedIds } from "./rules";
import type { Account } from "./types";

const account = (id: string, over: Partial<Account> = {}): Account => ({
  id,
  displayName: "Ana",
  email: `${id}@example.com`,
  username: `${id}@example.com`,
  imap: { host: "imap.example.com", port: 993, security: "tls" },
  smtp: { host: "smtp.example.com", port: 465, security: "tls" },
  auth: "password",
  ...over,
});

describe("sign in again", () => {
  it("is offered only for a paused OAuth account", () => {
    const google = account("g1", { auth: "google-oauth" });
    const microsoft = account("m1", { auth: "microsoft-oauth" });
    const microsoftWork = account("mw1", { auth: "microsoft-work-oauth" });
    const password = account("p1");
    expect(isOAuth(microsoftWork)).toBe(true);
    expect(showsSignInAgain(google, ["g1"])).toBe(true);
    expect(showsSignInAgain(microsoft, ["m1"])).toBe(true);
    expect(showsSignInAgain(microsoftWork, ["mw1"])).toBe(true);
    expect(showsSignInAgain(google, [])).toBe(false);
    expect(showsSignInAgain(password, ["p1"])).toBe(false);
    expect(showsSignInAgain(google, ["other"])).toBe(false);
  });
});

describe("account edit form", () => {
  setLocale("en");

  it("never prefills the password and sends blank as null", () => {
    const form = formFromAccount(account("a"));
    expect(form.password).toBe("");
    expect(toUpdate(form).password).toBeNull();
    expect(toUpdate({ ...form, password: "secret" }).password).toBe("secret");
  });

  it("trims names and hosts", () => {
    const form = { ...formFromAccount(account("a")), displayName: "  Ana M ", imapHost: " imap.x.com " };
    const u = toUpdate(form);
    expect(u.displayName).toBe("Ana M");
    expect(u.imap.host).toBe("imap.x.com");
  });

  it("validates like the add dialog", () => {
    const form = { ...formFromAccount(account("a")), displayName: " ", imapHost: "", smtpPort: 70000, imapPort: 0, username: "" };
    expect(Object.keys(editErrors(form, false)).sort()).toEqual(["displayName", "imapHost", "imapPort", "smtpPort", "username"]);
    expect(editErrors(formFromAccount(account("a")), false)).toEqual({});
  });

  it("only requires a name for OAuth accounts", () => {
    const form = { ...formFromAccount(account("g", { auth: "google-oauth" })), imapHost: "", username: "" };
    expect(editErrors(form, true)).toEqual({});
    expect(editErrors({ ...form, displayName: "" }, true)).toHaveProperty("displayName");
  });

  it("tests the connection only when a login detail changed", () => {
    const a = account("a");
    const form = formFromAccount(a);
    expect(needsConnectionTest(a, { ...form, displayName: "New name" })).toBe(false);
    expect(needsConnectionTest(a, { ...form, password: "x" })).toBe(true);
    expect(needsConnectionTest(a, { ...form, smtpPort: 587 })).toBe(true);
    expect(needsConnectionTest(a, { ...form, imapHost: " imap.example.com " })).toBe(false);
    const g = account("g", { auth: "google-oauth" });
    expect(needsConnectionTest(g, { ...formFromAccount(g), imapHost: "x" })).toBe(false);
    const m = account("m", { auth: "microsoft-oauth" });
    expect(needsConnectionTest(m, { ...formFromAccount(m), imapHost: "x" })).toBe(false);
    const mw = account("mw", { auth: "microsoft-work-oauth" });
    expect(needsConnectionTest(mw, { ...formFromAccount(mw), imapHost: "x" })).toBe(false);
  });

  it("requires the password again when a host changes", () => {
    const a = account("a");
    const form = formFromAccount(a);
    expect(hostChanged(a, { ...form, imapHost: "IMAP.example.com " })).toBe(false);
    expect(passwordRequired(a, { ...form, imapPort: 143 })).toBe(false);
    for (const change of [{ imapHost: "other.example.com" }, { smtpHost: "smtp2.example.com" }]) {
      const changed = { ...form, ...change };
      expect(passwordRequired(a, changed)).toBe(true);
      expect(editErrors(changed, false, a)).toHaveProperty("password");
      expect(editErrors({ ...changed, password: "pw" }, false, a)).toEqual({});
    }
    const g = account("g", { auth: "google-oauth" });
    expect(passwordRequired(g, { ...formFromAccount(g), imapHost: "x" })).toBe(false);
    const m = account("m", { auth: "microsoft-oauth" });
    expect(passwordRequired(m, { ...formFromAccount(m), imapHost: "x" })).toBe(false);
    const mw = account("mw", { auth: "microsoft-work-oauth" });
    expect(passwordRequired(mw, { ...formFromAccount(mw), imapHost: "x" })).toBe(false);
  });

  it("probes SMTP only when its settings, the username or the password changed", () => {
    const a = account("a");
    const form = formFromAccount(a);
    expect(needsSmtpTest(a, { ...form, imapPort: 143 })).toBe(false);
    expect(needsSmtpTest(a, { ...form, displayName: "X" })).toBe(false);
    expect(needsSmtpTest(a, { ...form, smtpSecurity: "starttls" })).toBe(true);
    expect(needsSmtpTest(a, { ...form, password: "x" })).toBe(true);
    expect(needsSmtpTest(a, { ...form, username: "u" })).toBe(true);
    const mw = account("mw", { auth: "microsoft-work-oauth" });
    expect(needsSmtpTest(mw, { ...formFromAccount(mw), smtpHost: "x" })).toBe(false);
  });

  it("describes the provider line", () => {
    expect(providerLine(account("a"))).toBe("imap.example.com");
    expect(providerLine(account("g", { auth: "google-oauth" }))).toContain("Google");
    expect(providerLine(account("m", { auth: "microsoft-oauth" }))).toContain("Microsoft");
    expect(providerLine(account("mw", { auth: "microsoft-work-oauth" }))).toBe("Microsoft 365");
  });
});

describe("account order", () => {
  const list = [account("a"), account("b"), account("c")];

  it("moves one step and by drag", () => {
    expect(reorderedIds(list, 0, 1)).toEqual(["b", "a", "c"]);
    expect(reorderedIds(list, 0, -1)).toBeNull();
    expect(dropIds(list, 2, 0)).toEqual(["c", "a", "b"]);
  });

  it("applies an order, keeping unlisted accounts at the end", () => {
    expect(inOrder(list, ["c", "a", "b"]).map((a) => a.id)).toEqual(["c", "a", "b"]);
    expect(inOrder(list, ["b", "zz"]).map((a) => a.id)).toEqual(["b", "a", "c"]);
  });
});
