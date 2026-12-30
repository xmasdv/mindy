// @vitest-environment happy-dom
import { cleanup, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { tick } from "svelte";
import { mail } from "#lib/store.svelte";
import { resetStore } from "#lib/test-support";
import type { Account } from "#lib/types";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const { default: AboutSettings } = await import("./AboutSettings.svelte");
const { default: AppearanceSettings } = await import("./AppearanceSettings.svelte");
const { default: GeneralSettings } = await import("./GeneralSettings.svelte");
const { default: ReadingSettings } = await import("./ReadingSettings.svelte");
const { default: NotificationSettings } = await import("./NotificationSettings.svelte");

beforeEach(() => resetStore(mail));
afterEach(cleanup);

describe("each setting lives in one tab only", () => {
  it("About shows the version, the updates and every link", async () => {
    render(AboutSettings);
    await tick();
    expect(screen.getByText(/^Version/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Check for updates" })).toBeTruthy();
    for (const name of [/^User guide/, /^Release notes/, /^Report a problem/, /^Repository/, /^License/, /^Copy support information/]) {
      expect(screen.getByRole("button", { name })).toBeTruthy();
    }
  });

  it("the reading pane lives in Reading and the list density in Appearance", () => {
    const reading = render(ReadingSettings);
    expect(screen.getByRole("radiogroup", { name: "Reading pane" })).toBeTruthy();
    reading.unmount();
    render(AppearanceSettings);
    expect(screen.getByRole("radiogroup", { name: "Density" })).toBeTruthy();
    expect(screen.queryByRole("radiogroup", { name: "Reading pane" })).toBeNull();
  });

  it("Reading has no remote-images row: that setting lives in Privacy and security", () => {
    render(ReadingSettings);
    expect(screen.queryByText("Remote images")).toBeNull();
  });

  it("Conversations toggle lives in Reading and not in General", () => {
    const reading = render(ReadingSettings);
    expect(screen.getByText("Group messages into conversations")).toBeTruthy();
    reading.unmount();

    render(GeneralSettings);
    expect(screen.queryByText("Group messages into conversations")).toBeNull();
  });

  it("the delay in seconds appears only when marking as read after a delay", async () => {
    mail.prefs.reading = { mode: "open", seconds: 2 };
    render(ReadingSettings);
    expect(screen.queryByRole("spinbutton")).toBeNull();
    mail.prefs.reading = { mode: "delay", seconds: 2 };
    await tick();
    expect((screen.getByRole("spinbutton", { name: /^Seconds before marking as read/ }) as HTMLInputElement).value).toBe("2");
  });

  it("checking for new mail is one titled group with one row per account, named by the account", () => {
    mail.accounts.items = [
      { id: "a", email: "ada@example.com", displayName: "Ada" },
      { id: "b", email: "grace@example.test", displayName: "Grace" },
    ] as Account[];
    render(NotificationSettings);
    expect(screen.getAllByText("Check for new mail")).toHaveLength(1);
    expect(screen.getByText("Ada")).toBeTruthy();
    expect(screen.getByText("grace@example.test")).toBeTruthy();
  });
});
