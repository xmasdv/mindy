// @vitest-environment happy-dom
import { render, screen, waitFor, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const openExternal = vi.fn(async (_href: string) => true);
const googleSignInAvailable = vi.fn(async () => false);
// The Google sign-in waits until Cancel (or closing the dialog) rejects it, as the backend does.
let rejectGoogle: ((reason: unknown) => void) | null = null;
const addGoogleAccount = vi.fn((_hint?: string) => new Promise<never>((_resolve, reject) => { rejectGoogle = reject; }));
const cancelSignIn = vi.fn(async () => {
  rejectGoogle?.({ kind: "auth", detail: "cancelled", message: "the sign-in was cancelled" });
  rejectGoogle = null;
  return null;
});
const microsoftSignInAvailable = vi.fn(async () => false);
const addMicrosoftAccount = vi.fn(async (loginHint?: string) => ({
  id: "ms-1",
  displayName: "Ana",
  email: loginHint ?? "ana@hotmail.com",
  username: loginHint ?? "ana@hotmail.com",
  imap: { host: "outlook.office365.com", port: 993, security: "tls" as const },
  smtp: { host: "smtp-mail.outlook.com", port: 587, security: "starttls" as const },
  auth: "microsoft-oauth" as const,
}));
vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));
vi.mock("#lib/store.svelte", () => ({
  mail: {
    accountAdded: vi.fn(async () => {}),
  },
}));
vi.mock("#lib/api", () => ({
  api: {
    googleSignInAvailable: () => googleSignInAvailable(),
    addGoogleAccount: (hint?: string) => addGoogleAccount(hint),
    cancelSignIn: () => cancelSignIn(),
    microsoftSignInAvailable: () => microsoftSignInAvailable(),
    addMicrosoftAccount: (hint?: string) => addMicrosoftAccount(hint),
    discoverMailSettings: vi.fn(async () => null),
  },
  openExternal: (href: string) => openExternal(href),
}));

const { default: AddAccountDialog } = await import("./AddAccountDialog.svelte");

async function choose(label: string) {
  const user = userEvent.setup();
  render(AddAccountDialog, { onclose: vi.fn() });
  await tick();
  await user.click(screen.getByRole("radio", { name: label, hidden: true }));
  return user;
}

describe("add account: Google sign-in can be cancelled", () => {
  beforeEach(() => {
    googleSignInAvailable.mockImplementation(async () => true);
    cancelSignIn.mockClear();
  });
  afterEach(() => {
    googleSignInAvailable.mockImplementation(async () => false);
  });

  async function startGoogleSignIn() {
    const user = userEvent.setup();
    const onclose = vi.fn();
    render(AddAccountDialog, { onclose });
    await user.click(await screen.findByRole("radio", { name: "Google (no password)", hidden: true }));
    await user.click(screen.getByRole("button", { name: "Continue with Google", hidden: true }));
    return { user, onclose, oauth: document.querySelector(".oauth") as HTMLElement };
  }

  it("Cancel ends the waiting state, cancels the sign-in and reports no error", async () => {
    const { user, oauth } = await startGoogleSignIn();
    expect(within(oauth).getByText("Complete sign-in in your browser…")).toBeTruthy();

    await user.click(within(oauth).getByRole("button", { name: "Cancel" }));

    await waitFor(() => expect(screen.queryByText("Complete sign-in in your browser…")).toBeNull());
    expect(cancelSignIn).toHaveBeenCalledTimes(1);
    expect(screen.queryByText(/cancelled/)).toBeNull();
  });

  it("closing the dialog while the browser sign-in waits cancels it", async () => {
    const { user, onclose } = await startGoogleSignIn();

    await user.click(screen.getByRole("button", { name: "Close" }));

    expect(cancelSignIn).toHaveBeenCalledTimes(1);
    expect(onclose).toHaveBeenCalled();
  });
});

describe("add account: Microsoft personal accounts", () => {
  beforeEach(() => {
    microsoftSignInAvailable.mockReset().mockResolvedValue(false);
    addMicrosoftAccount.mockClear();
  });

  it("explains that Hotmail and Outlook.com cannot be added yet when Microsoft sign-in is unavailable", async () => {
    const user = userEvent.setup();
    render(AddAccountDialog, { onclose: vi.fn() });
    await tick();
    expect(screen.queryByRole("radio", { name: "Outlook / Hotmail (no password)", hidden: true })).toBeNull();
    await user.type(screen.getByLabelText("Email"), "ana@hotmail.com");
    const notice = screen.getByText(/Microsoft does not allow passwords/);
    expect(notice).toBeTruthy();
    expect(screen.getByRole("button", { name: "Add account", hidden: true }).hasAttribute("disabled")).toBe(true);
  });

  it("shows Microsoft chip and replaces the unavailable notice when configured", async () => {
    microsoftSignInAvailable.mockResolvedValue(true);
    const user = userEvent.setup();
    const onclose = vi.fn();
    render(AddAccountDialog, { onclose });
    await tick();
    await tick();
    const msChip = screen.getByRole("radio", { name: "Outlook / Hotmail (no password)", hidden: true });
    expect(msChip).toBeTruthy();

    await user.type(screen.getByLabelText("Email"), "ana@outlook.com");
    expect(screen.queryByText(/which Mindy does not offer yet/)).toBeNull();
    expect(screen.getByText(/Microsoft requires signing in with Microsoft/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Add account", hidden: true }).hasAttribute("disabled")).toBe(true);

    await user.click(screen.getByRole("button", { name: "Sign in with Microsoft", hidden: true }));
    expect(addMicrosoftAccount).toHaveBeenCalledWith("ana@outlook.com");
    expect(onclose).toHaveBeenCalled();
  });

  it("selecting the Microsoft chip shows a plain explainer without the Google unverified warning and passes login_hint", async () => {
    microsoftSignInAvailable.mockResolvedValue(true);
    const user = userEvent.setup();
    const onclose = vi.fn();
    render(AddAccountDialog, { onclose });
    const msChip = await screen.findByRole("radio", { name: "Outlook / Hotmail (no password)", hidden: true });
    await user.click(msChip);

    expect(screen.getByRole("heading", { name: /Sign in with your Microsoft account/i, hidden: true })).toBeTruthy();
    expect(screen.queryByText(/Google hasn't verified this app/i)).toBeNull();
    expect(screen.queryByLabelText("Password")).toBeNull();

    await user.type(screen.getByLabelText(/Email/i), "ana@hotmail.com");
    await user.click(screen.getByRole("button", { name: "Continue with Microsoft", hidden: true }));
    expect(addMicrosoftAccount).toHaveBeenCalledWith("ana@hotmail.com");
    expect(onclose).toHaveBeenCalled();
  });

  it("other addresses can still be submitted", async () => {
    const user = userEvent.setup();
    render(AddAccountDialog, { onclose: vi.fn() });
    await tick();
    await user.type(screen.getByLabelText("Email"), "ana@example.com");
    expect(screen.queryByText(/Microsoft does not allow passwords/)).toBeNull();
    expect(screen.getByRole("button", { name: "Add account", hidden: true }).hasAttribute("disabled")).toBe(false);
  });
});

describe("add account: Google sign-in explainer", () => {
  beforeEach(() => {
    googleSignInAvailable.mockImplementation(async () => true);
    addGoogleAccount.mockClear();
    openExternal.mockClear();
  });

  afterEach(() => {
    googleSignInAvailable.mockImplementation(async () => false);
  });

  it("places Google (no password) first in the provider row when available and hides it when unavailable", async () => {
    const user = userEvent.setup();
    render(AddAccountDialog, { onclose: vi.fn() });
    const googleChip = await screen.findByRole("radio", { name: "Google (no password)", hidden: true });
    const radios = screen.getAllByRole("radio", { hidden: true });
    expect(radios[0]).toBe(googleChip);
    expect(radios.some((r) => r.textContent?.trim() === "Gmail")).toBe(true);
    await user.click(googleChip);
    expect(googleChip.getAttribute("aria-checked")).toBe("true");
  });

  it("replaces password fields with the plain explainer, copies the AI question, opens GitHub and Privacy Policy, and passes login_hint", async () => {
    const user = userEvent.setup();
    render(AddAccountDialog, { onclose: vi.fn() });

    await user.type(screen.getByLabelText("Email"), "ada@gmail.com");
    await user.click(await screen.findByRole("radio", { name: "Google (no password)", hidden: true }));

    expect(screen.queryByLabelText("Password")).toBeNull();
    expect(screen.getByRole("heading", { name: "Sign in with your Google account, no password", hidden: true })).toBeTruthy();
    expect(screen.getByText(/read, compose, send, and delete your emails/i)).toBeTruthy();
    expect(screen.getByText(/Google hasn't verified this app/i)).toBeTruthy();
    expect(screen.getByText(/Mindy has no servers of its own/i)).toBeTruthy();

    await user.click(screen.getByRole("button", { name: "Privacy policy", hidden: true }));
    expect(openExternal).toHaveBeenCalledWith("https://mindy.becominds.com/privacy.html");

    await user.click(screen.getByRole("button", { name: "View code on GitHub", hidden: true }));
    expect(openExternal).toHaveBeenCalledWith("https://github.com/xmasdv/mindy");

    const writeText = vi.spyOn(navigator.clipboard, "writeText").mockResolvedValue();
    await user.click(screen.getByRole("button", { name: "Copy question for my AI", hidden: true }));
    expect(writeText).toHaveBeenCalledTimes(1);
    const copied = writeText.mock.calls[0][0];
    expect(copied).toContain("https://github.com/xmasdv/mindy");
    expect(copied).toContain("https://mindy.becominds.com/privacy.html");
    expect(copied).not.toContain("ada@gmail.com");
    expect(await screen.findByText("Copied")).toBeTruthy();

    await user.click(screen.getByRole("button", { name: "Continue with Google", hidden: true }));
    expect(addGoogleAccount).toHaveBeenCalledWith("ada@gmail.com");
  });
});

describe("add account: app password help", () => {
  beforeEach(() => openExternal.mockClear());

  it.each([
    ["Gmail", "Create an app password at Google", "https://myaccount.google.com/apppasswords"],
    ["iCloud", "Create an app password at Apple", "https://account.apple.com/"],
    ["Yahoo", "Create an app password at Yahoo", "https://login.yahoo.com/myaccount/security"],
    ["Fastmail", "Create an app password at Fastmail", "https://app.fastmail.com/settings/security"],
  ])("%s explains app passwords and opens the provider's page", async (label, button, url) => {
    const user = await choose(label);
    const hint = document.getElementById("acc-password-hint");
    expect(hint?.textContent).toContain("app password");
    await user.click(screen.getByRole("button", { name: button, hidden: true }));
    expect(openExternal).toHaveBeenCalledWith(url);
  });

  it("Gmail shows the 2-Step Verification prerequisite and link outside the collapsed steps", async () => {
    const user = await choose("Gmail");
    const details = screen.getByText("How do I get one?", { selector: "summary" }).closest("details")!;
    expect(details.open).toBe(false);
    expect(details.querySelectorAll("ol > li").length).toBeGreaterThanOrEqual(3);

    const twoSvButton = screen.getByRole("button", { name: "Turn on 2-Step Verification", hidden: true });
    expect(details.contains(twoSvButton)).toBe(false);
    expect(twoSvButton.closest(".field")?.textContent).toMatch(/2-Step Verification/i);
    expect(twoSvButton.closest(".field")?.textContent).toMatch(/not available|unavailable/i);

    await user.click(twoSvButton);
    expect(openExternal).toHaveBeenCalledWith("https://myaccount.google.com/signinoptions/twosv");
  });

  it("non-Gmail providers do not show the Gmail 2-Step Verification link", async () => {
    await choose("iCloud");
    expect(screen.queryByRole("button", { name: "Turn on 2-Step Verification", hidden: true })).toBeNull();
  });

  it("a custom server shows no provider link or steps", async () => {
    await choose("Custom");
    expect(screen.queryByRole("button", { name: /Create an app password/, hidden: true })).toBeNull();
    expect(screen.queryByText("How do I get one?")).toBeNull();
  });
});
