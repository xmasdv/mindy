// @vitest-environment happy-dom
import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { tick } from "svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";

const openExternal = vi.fn(async (_href: string) => true);
vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));
vi.mock("#lib/api", () => ({
  api: {
    googleSignInAvailable: vi.fn(async () => false),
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

describe("add account: Microsoft personal accounts", () => {
  it("explains that Hotmail and Outlook.com cannot be added yet and does not submit", async () => {
    const user = userEvent.setup();
    render(AddAccountDialog, { onclose: vi.fn() });
    await tick();
    await user.type(screen.getByLabelText("Email"), "ana@hotmail.com");
    const notice = screen.getByText(/Microsoft does not allow passwords/);
    expect(notice).toBeTruthy();
    expect(screen.getByRole("button", { name: "Add account", hidden: true }).hasAttribute("disabled")).toBe(true);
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

  it("Gmail lists the steps, with a link to turn on 2-Step Verification", async () => {
    const user = await choose("Gmail");
    const details = screen.getByText("How do I get one?", { selector: "summary" }).closest("details")!;
    expect(details.querySelectorAll("ol > li").length).toBeGreaterThanOrEqual(3);
    await user.click(screen.getByRole("button", { name: "Turn on 2-Step Verification", hidden: true }));
    expect(openExternal).toHaveBeenCalledWith("https://myaccount.google.com/signinoptions/twosv");
  });

  it("a custom server shows no provider link or steps", async () => {
    await choose("Custom");
    expect(screen.queryByRole("button", { name: /Create an app password/, hidden: true })).toBeNull();
    expect(screen.queryByText("How do I get one?")).toBeNull();
  });
});
