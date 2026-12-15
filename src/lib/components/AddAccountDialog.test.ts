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
    await user.click(await screen.findByRole("button", { name: "Sign in with Google" }));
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
    expect(screen.queryByRole("button", { name: "Sign in with Microsoft", hidden: true })).toBeNull();
    await user.type(screen.getByLabelText("Email"), "ana@hotmail.com");
    const notice = screen.getByText(/Microsoft does not allow passwords/);
    expect(notice).toBeTruthy();
    expect(screen.getByRole("button", { name: "Add account", hidden: true }).hasAttribute("disabled")).toBe(true);
  });

  it("shows Sign in with Microsoft and replaces the unavailable notice when configured", async () => {
    microsoftSignInAvailable.mockResolvedValue(true);
    const user = userEvent.setup();
    const onclose = vi.fn();
    render(AddAccountDialog, { onclose });
    await tick();
    await tick();
    const topButton = screen.getByRole("button", { name: "Sign in with Microsoft", hidden: true });
    expect(topButton).toBeTruthy();

    await user.type(screen.getByLabelText("Email"), "ana@outlook.com");
    expect(screen.queryByText(/which Mindy does not offer yet/)).toBeNull();
    expect(screen.getByText(/Microsoft requires signing in with Microsoft/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Add account", hidden: true }).hasAttribute("disabled")).toBe(true);

    const buttons = screen.getAllByRole("button", { name: "Sign in with Microsoft", hidden: true });
    expect(buttons.length).toBe(2);
    await user.click(buttons[1]);
    expect(addMicrosoftAccount).toHaveBeenCalledWith("ana@outlook.com");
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
