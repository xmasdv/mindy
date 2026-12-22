// @vitest-environment happy-dom
import { cleanup, render, screen, waitFor } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const openExternal = vi.fn(async (_href: string) => true);
const googleSignInAvailable = vi.fn(async () => false);
// The Google sign-in waits until Cancel (or closing the dialog) rejects it, as the backend does.
let rejectGoogle: ((reason: unknown) => void) | null = null;
let resolveGoogle: ((account: unknown) => void) | null = null;
const addGoogleAccount = vi.fn((_hint?: string) => new Promise<never>((resolve, reject) => {
  resolveGoogle = resolve as (account: unknown) => void;
  rejectGoogle = reject;
}));
const cancelSignIn = vi.fn(async () => {
  rejectGoogle?.({ kind: "auth", detail: "cancelled", message: "the sign-in was cancelled" });
  rejectGoogle = null;
  resolveGoogle = null;
  return null;
});
const microsoftSignInAvailable = vi.fn(async () => false);
const addMicrosoftAccount = vi.fn(async (loginHint?: string, kind?: "personal" | "work") => ({
  id: "ms-1",
  displayName: "Ana",
  email: loginHint ?? (kind === "work" ? "ana@contoso.com" : "ana@hotmail.com"),
  username: loginHint ?? (kind === "work" ? "ana@contoso.com" : "ana@hotmail.com"),
  imap: { host: "outlook.office365.com", port: 993, security: "tls" as const },
  smtp: { host: kind === "work" ? "smtp.office365.com" : "smtp-mail.outlook.com", port: 587, security: "starttls" as const },
  auth: (kind === "work" ? "microsoft-work-oauth" : "microsoft-oauth") as "microsoft-oauth" | "microsoft-work-oauth",
}));
const addPasswordAccount = vi.fn(async (input: { email: string; displayName: string }) => ({
  id: "pw-1",
  displayName: input.displayName,
  email: input.email,
  username: input.email,
  imap: { host: "imap.example.com", port: 993, security: "tls" as const },
  smtp: { host: "smtp.example.com", port: 465, security: "tls" as const },
  auth: "password" as const,
}));
const discoverMailSettings = vi.fn<(_email: string) => Promise<unknown>>(async () => null);
const accountAdded = vi.fn(async () => {});

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));
vi.mock("#lib/store.svelte", () => ({
  mail: {
    accountAdded: (_account: unknown) => accountAdded(),
  },
}));
vi.mock("#lib/api", () => ({
  api: {
    googleSignInAvailable: () => googleSignInAvailable(),
    addGoogleAccount: (hint?: string) => addGoogleAccount(hint),
    cancelSignIn: () => cancelSignIn(),
    microsoftSignInAvailable: () => microsoftSignInAvailable(),
    addMicrosoftAccount: (hint?: string, kind?: "personal" | "work") => addMicrosoftAccount(hint, kind),
    addPasswordAccount: (input: { email: string; displayName: string }) => addPasswordAccount(input),
    discoverMailSettings: (email: string) => discoverMailSettings(email),
  },
  openExternal: (href: string) => openExternal(href),
}));

const { default: AddAccountDialog } = await import("./AddAccountDialog.svelte");

afterEach(() => {
  cleanup();
});

describe("add account: step 1 and navigation", () => {
  beforeEach(() => {
    googleSignInAvailable.mockResolvedValue(true);
    microsoftSignInAvailable.mockResolvedValue(true);
  });

  it("renders 5 provider tiles on step 1 and moves focus to the step heading on navigation", async () => {
    const user = userEvent.setup();
    render(AddAccountDialog, { onclose: vi.fn() });
    await tick();

    expect(screen.getByRole("heading", { name: "Which email do you want to add?", hidden: true })).toBeTruthy();
    await waitFor(() => {
      const tiles = screen.getAllByRole("button", { hidden: true }).filter((b) => b.classList.contains("provider-tile"));
      expect(tiles).toHaveLength(5);
    });

    await user.click(screen.getByRole("button", { name: /Gmail/i, hidden: true }));
    const gmailHeading = screen.getByRole("heading", { name: "Connect Gmail", hidden: true });
    expect(gmailHeading).toBeTruthy();
    expect(document.activeElement).toBe(gmailHeading);

    await user.click(screen.getByRole("button", { name: "Back", hidden: true }));
    const step1Heading = screen.getByRole("heading", { name: "Which email do you want to add?", hidden: true });
    expect(document.activeElement).toBe(step1Heading);
  });
});

describe("add account: Google sign-in can be cancelled", () => {
  beforeEach(() => {
    googleSignInAvailable.mockImplementation(async () => true);
    cancelSignIn.mockClear();
    addGoogleAccount.mockClear();
    rejectGoogle = null;
    resolveGoogle = null;
  });
  afterEach(() => {
    googleSignInAvailable.mockImplementation(async () => false);
  });

  async function startGoogleSignIn() {
    const user = userEvent.setup();
    const onclose = vi.fn();
    render(AddAccountDialog, { onclose });
    await tick();
    await user.click(screen.getByRole("button", { name: /Gmail/i, hidden: true }));
    await user.click(screen.getByRole("button", { name: "Continue with Google", hidden: true }));
    return { user, onclose };
  }

  it("Cancel ends the waiting state, cancels the sign-in and reports no error", async () => {
    const { user } = await startGoogleSignIn();
    expect(screen.getByText("Complete sign-in in your browser…")).toBeTruthy();

    await user.click(screen.getByRole("button", { name: "Cancel", hidden: true }));

    await waitFor(() => expect(screen.queryByText("Complete sign-in in your browser…")).toBeNull());
    expect(cancelSignIn).toHaveBeenCalledTimes(1);
    expect(screen.queryByText(/cancelled/)).toBeNull();
  });

  it("closing the dialog while the browser sign-in waits cancels it", async () => {
    const { user, onclose } = await startGoogleSignIn();

    await user.click(screen.getByRole("button", { name: "Close", hidden: true }));

    expect(cancelSignIn).toHaveBeenCalledTimes(1);
    expect(onclose).toHaveBeenCalled();
  });
});

describe("add account: Gmail explainer, disclosure, error and success states", () => {
  beforeEach(() => {
    googleSignInAvailable.mockResolvedValue(true);
    addGoogleAccount.mockClear();
    accountAdded.mockClear();
    openExternal.mockClear();
    rejectGoogle = null;
    resolveGoogle = null;
  });

  it("shows the collapsed Why? disclosure, expands to reveal steps, copies AI question, and opens links", async () => {
    const user = userEvent.setup();
    render(AddAccountDialog, { onclose: vi.fn() });
    await tick();

    await user.click(screen.getByRole("button", { name: /Gmail/i, hidden: true }));
    expect(screen.queryByLabelText("Password")).toBeNull();

    const whyBtn = screen.getByRole("button", { name: "Why?", hidden: true });
    expect(whyBtn.getAttribute("aria-expanded")).toBe("false");
    expect(screen.queryByText(/Google hasn't verified this app/i)).toBeNull();

    await user.click(whyBtn);
    expect(whyBtn.getAttribute("aria-expanded")).toBe("true");
    expect(screen.getByText(/Google hasn't verified this app/i)).toBeTruthy();
    expect(screen.getByText(/read, write, send, and delete/i)).toBeTruthy();
    expect(screen.getByText(/Mindy has no servers:/i)).toBeTruthy();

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
    expect(copied).not.toContain("@");
    expect(await screen.findByText("Copied")).toBeTruthy();
  });

  it("shows error state with retry and app-password fallback when Google sign-in fails", async () => {
    const user = userEvent.setup();
    render(AddAccountDialog, { onclose: vi.fn() });
    await tick();

    await user.click(screen.getByRole("button", { name: /Gmail/i, hidden: true }));
    await user.click(screen.getByRole("button", { name: "Continue with Google", hidden: true }));

    rejectGoogle?.({ kind: "auth", detail: "denied", message: "Permission was denied." });
    await waitFor(() => expect(screen.getByText("We couldn't connect your Google account")).toBeTruthy());
    expect(screen.getByText(/No changes were saved\./)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Try again with Google", hidden: true })).toBeTruthy();

    await user.click(screen.getByRole("button", { name: "Use an app password", hidden: true }));
    expect(screen.getByLabelText("App password")).toBeTruthy();
  });

  it("shows success state after Google sign-in succeeds and closes on Go to my inbox", async () => {
    const user = userEvent.setup();
    const onclose = vi.fn();
    render(AddAccountDialog, { onclose });
    await tick();

    await user.click(screen.getByRole("button", { name: /Gmail/i, hidden: true }));
    await user.click(screen.getByRole("button", { name: "Continue with Google", hidden: true }));

    resolveGoogle?.({
      id: "g-1",
      displayName: "Ada",
      email: "ada@gmail.com",
      username: "ada@gmail.com",
      imap: { host: "imap.gmail.com", port: 993, security: "tls" },
      smtp: { host: "smtp.gmail.com", port: 465, security: "tls" },
      auth: "google-oauth",
    });

    await waitFor(() => expect(screen.getByText("Account added!")).toBeTruthy());
    expect(screen.getByText("ada@gmail.com")).toBeTruthy();
    expect(accountAdded).toHaveBeenCalledTimes(1);
    expect(onclose).not.toHaveBeenCalled();

    await user.click(screen.getByRole("button", { name: "Go to my inbox", hidden: true }));
    expect(onclose).toHaveBeenCalledWith(true);
  });

  it("routes Gmail tile straight to the app-password form when Google sign-in is unavailable", async () => {
    googleSignInAvailable.mockResolvedValue(false);
    const user = userEvent.setup();
    render(AddAccountDialog, { onclose: vi.fn() });
    await tick();

    await user.click(screen.getByRole("button", { name: /Gmail/i, hidden: true }));
    expect(screen.getByLabelText("App password")).toBeTruthy();
    const twoSvButton = screen.getByRole("button", { name: "Turn on 2-Step Verification", hidden: true });
    await user.click(twoSvButton);
    expect(openExternal).toHaveBeenCalledWith("https://myaccount.google.com/signinoptions/twosv");
  });
});

describe("add account: Microsoft personal accounts", () => {
  beforeEach(() => {
    microsoftSignInAvailable.mockReset().mockResolvedValue(false);
    addMicrosoftAccount.mockClear();
  });

  it("hides Outlook tile and explains Hotmail/Outlook.com cannot be added when Microsoft sign-in is unavailable", async () => {
    const user = userEvent.setup();
    render(AddAccountDialog, { onclose: vi.fn() });
    await tick();

    expect(screen.queryByRole("button", { name: /Outlook \/ Hotmail/i, hidden: true })).toBeNull();
    await user.click(screen.getByRole("button", { name: /Other account/i, hidden: true }));

    await user.type(screen.getByLabelText("Email"), "ana@hotmail.com");
    expect(screen.getByText(/Microsoft does not allow passwords/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Add account", hidden: true }).hasAttribute("disabled")).toBe(true);
  });

  it("routes outlook/hotmail addresses typed in Other account to the Outlook screen with explanation and passes login_hint", async () => {
    microsoftSignInAvailable.mockResolvedValue(true);
    const user = userEvent.setup();
    const onclose = vi.fn();
    render(AddAccountDialog, { onclose });
    await tick();

    await user.click(screen.getByRole("button", { name: /Other account/i, hidden: true }));
    const emailInput = screen.getByLabelText("Email");
    await user.type(emailInput, "ana@outlook.com");
    await user.tab();

    expect(screen.getByRole("heading", { name: "Connect Outlook / Hotmail", hidden: true })).toBeTruthy();
    expect(screen.getByText(/Microsoft requires signing in with Microsoft/)).toBeTruthy();
    expect(screen.queryByText(/Google hasn't verified this app/i)).toBeNull();

    await user.click(screen.getByRole("button", { name: "Continue with Microsoft", hidden: true }));
    expect(addMicrosoftAccount).toHaveBeenCalledWith("ana@outlook.com", "personal");
    await waitFor(() => expect(screen.getByText("Account added!")).toBeTruthy());
    await user.click(screen.getByRole("button", { name: "Go to my inbox", hidden: true }));
    expect(onclose).toHaveBeenCalledWith(true);
  });

  it("selecting Outlook tile shows Personal vs Work or school selector and passes chosen kind", async () => {
    microsoftSignInAvailable.mockResolvedValue(true);
    const user = userEvent.setup();
    render(AddAccountDialog, { onclose: vi.fn() });
    await tick();

    await user.click(screen.getByRole("button", { name: /Outlook \/ Hotmail/i, hidden: true }));
    expect(screen.getByRole("heading", { name: "Connect Outlook / Hotmail", hidden: true })).toBeTruthy();
    expect(screen.queryByText(/Google hasn't verified this app/i)).toBeNull();
    expect(screen.queryByLabelText("Password")).toBeNull();

    const personalRadio = screen.getByRole("radio", { name: /Personal/i, hidden: true }) as HTMLInputElement;
    const workRadio = screen.getByRole("radio", { name: /Work or school/i, hidden: true }) as HTMLInputElement;
    expect(personalRadio.checked).toBe(true);
    expect(workRadio.checked).toBe(false);

    await user.click(workRadio);
    expect(workRadio.checked).toBe(true);
    expect(screen.getByText(/Microsoft 365/i)).toBeTruthy();

    await user.click(screen.getByRole("button", { name: "Continue with Microsoft", hidden: true }));
    expect(addMicrosoftAccount).toHaveBeenCalledWith(undefined, "work");
    await waitFor(() => expect(screen.getByText("Account added!")).toBeTruthy());
  });

  it("locks personal Microsoft domain routed from Other account to personal without showing the selector", async () => {
    microsoftSignInAvailable.mockResolvedValue(true);
    const user = userEvent.setup();
    render(AddAccountDialog, { onclose: vi.fn() });
    await tick();

    await user.click(screen.getByRole("button", { name: /Other account/i, hidden: true }));
    await user.type(screen.getByLabelText("Email"), "ana@hotmail.com");
    await user.tab();

    expect(screen.queryByRole("radiogroup", { hidden: true })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Continue with Microsoft", hidden: true }));
    expect(addMicrosoftAccount).toHaveBeenCalledWith("ana@hotmail.com", "personal");
  });
});

describe("add account: iCloud, Yahoo and Other account", () => {
  beforeEach(() => {
    openExternal.mockClear();
    discoverMailSettings.mockReset().mockResolvedValue(null);
    addPasswordAccount.mockClear();
  });

  it.each([
    ["iCloud", "Create an app password at Apple", "https://account.apple.com/"],
    ["Yahoo", "Create an app password at Yahoo", "https://login.yahoo.com/myaccount/security"],
  ])("%s shows app password disclosure and opens provider link", async (tileName, linkName, url) => {
    const user = userEvent.setup();
    render(AddAccountDialog, { onclose: vi.fn() });
    await tick();

    await user.click(screen.getByRole("button", { name: new RegExp(tileName, "i"), hidden: true }));
    const details = screen.getByText("How do I get an app password?").closest("details")!;
    expect(details.open).toBe(false);
    await user.click(details.querySelector("summary")!);
    expect(details.open).toBe(true);
    await user.click(screen.getByRole("button", { name: linkName, hidden: true }));
    expect(openExternal).toHaveBeenCalledWith(url);
  });

  it("Other account keeps Advanced options collapsed when autodiscovery succeeds and expands when it fails", async () => {
    discoverMailSettings.mockResolvedValueOnce({
      imap: { host: "imap.estudio.com", port: 993, security: "tls" },
      smtp: { host: "smtp.estudio.com", port: 465, security: "tls" },
    });

    const user = userEvent.setup();
    render(AddAccountDialog, { onclose: vi.fn() });
    await tick();

    await user.click(screen.getByRole("button", { name: /Other account/i, hidden: true }));
    const emailInput = screen.getByLabelText("Email");
    await user.type(emailInput, "ada@estudio.com");
    await user.tab();

    await waitFor(() => expect(screen.getByText("Settings automatically detected for estudio.com")).toBeTruthy());
    const advDetails = screen.getByText("Advanced options").closest("details")!;
    expect(advDetails.open).toBe(false);

    discoverMailSettings.mockResolvedValueOnce(null);
    await user.clear(emailInput);
    await user.type(emailInput, "ada@unknown-domain.test");
    await user.tab();

    await waitFor(() => expect(screen.getByText("We couldn't detect the server. Fill in your provider's details.")).toBeTruthy());
    const serverDetails = screen.getByText("Server settings").closest("details")!;
    expect(serverDetails.open).toBe(true);
  });

  it("Other account applies Fastmail preset automatically when a fastmail.com address is typed", async () => {
    const user = userEvent.setup();
    render(AddAccountDialog, { onclose: vi.fn() });
    await tick();

    await user.click(screen.getByRole("button", { name: /Other account/i, hidden: true }));
    await user.type(screen.getByLabelText("Email"), "ada@fastmail.com");

    expect(screen.getByText("Settings automatically detected for fastmail.com")).toBeTruthy();
    expect(screen.getByText("How do I get an app password?")).toBeTruthy();
  });
});
