// @vitest-environment happy-dom
import { describe, expect, it, beforeEach } from "vitest";
import { render, fireEvent } from "@testing-library/svelte";
import MessageFrame from "./MessageFrame.svelte";
import AppearanceSettings from "./AppearanceSettings.svelte";
import { theme } from "#lib/theme.svelte";
import { DARK_MESSAGES_KEY } from "#lib/themes";
import { buildMailCorpus } from "#lib/dark-mail.fixtures";

describe("MessageFrame dark-mode rendering", () => {
  beforeEach(() => {
    localStorage.clear();
    theme.set("light");
    theme.setDarkMessages(true);
  });

  it("keeps light and Brisa themes byte-identical to light rendering across the entire 14-case corpus", () => {
    const corpus = buildMailCorpus();
    for (const fixture of corpus) {
      theme.set("light");
      const light = render(MessageFrame, { props: { html: fixture.html, title: fixture.name } });
      const lightDoc = light.container.querySelector("iframe")!.getAttribute("srcdoc")!;
      light.unmount();

      theme.set("brisa");
      const brisa = render(MessageFrame, { props: { html: fixture.html, title: fixture.name } });
      const brisaDoc = brisa.container.querySelector("iframe")!.getAttribute("srcdoc")!;
      brisa.unmount();

      theme.set("dark");
      const original = render(MessageFrame, {
        props: { html: fixture.html, title: fixture.name, originalColours: true },
      });
      const originalDoc = original.container.querySelector("iframe")!.getAttribute("srcdoc")!;
      original.unmount();

      expect(lightDoc).toContain('<meta name="color-scheme" content="light">');
      if (fixture.nativeDark) {
        expect(lightDoc).not.toContain("prefers-color-scheme: dark");
        expect(lightDoc).toContain("background-color: #ffffff");
      } else {
        expect(lightDoc).toContain(`<body>${fixture.html}</body>`);
      }
      expect(brisaDoc).toBe(lightDoc);
      expect(originalDoc).toBe(lightDoc);
    }
  });

  it("switches to dark color-scheme and adapted HTML in dark theme without adding scripts or changing sandbox", () => {
    theme.set("dark");
    const html = '<div style="background-color:#ffffff;color:#111111">Hello dark reader</div>';
    const { container, unmount } = render(MessageFrame, { props: { html, title: "Dark test" } });
    const iframe = container.querySelector("iframe")!;
    const srcdoc = iframe.getAttribute("srcdoc")!;

    expect(iframe.getAttribute("sandbox")).toBe("allow-same-origin");
    expect(iframe.classList.contains("dark")).toBe(true);
    expect(srcdoc).toContain('<meta name="color-scheme" content="dark">');
    expect(srcdoc).toContain("color-scheme: dark;");
    expect(srcdoc).not.toContain("<script");
    expect(srcdoc).not.toContain("#ffffff");
    unmount();
  });

  it("honours the darkMessages preference when turned off", () => {
    theme.set("dark");
    theme.setDarkMessages(false);
    const html = '<p style="color:#111111">Stay light</p>';
    const { container, unmount } = render(MessageFrame, { props: { html, title: "Setting off" } });
    const iframe = container.querySelector("iframe")!;
    expect(iframe.classList.contains("dark")).toBe(false);
    expect(iframe.getAttribute("srcdoc")).toContain('<meta name="color-scheme" content="light">');
    expect(iframe.getAttribute("srcdoc")).toContain(`<body>${html}</body>`);
    unmount();
  });

  it("reacts to OS colour-scheme changes when theme preference is system", () => {
    theme.set("system");
    theme.onSystemChange(false);
    const html = '<p style="color:#111111">Follow system</p>';
    const { container, unmount } = render(MessageFrame, { props: { html, title: "System" } });
    const iframe = container.querySelector("iframe")!;
    expect(iframe.getAttribute("srcdoc")).toContain('<meta name="color-scheme" content="light">');

    theme.onSystemChange(true);
    expect(theme.resolved.scheme).toBe("dark");
    unmount();
  });
});

describe("AppearanceSettings dark messages switch", () => {
  beforeEach(() => {
    localStorage.clear();
    theme.set("dark");
    theme.setDarkMessages(true);
  });

  it("defaults to on and persists toggling the setting", async () => {
    const { getByRole, unmount } = render(AppearanceSettings);
    const toggle = getByRole("switch") as HTMLInputElement;
    expect(toggle.checked).toBe(true);

    await fireEvent.click(toggle);
    expect(theme.darkMessages).toBe(false);
    expect(localStorage.getItem(DARK_MESSAGES_KEY)).toBe("false");

    await fireEvent.click(toggle);
    expect(theme.darkMessages).toBe(true);
    expect(localStorage.getItem(DARK_MESSAGES_KEY)).toBe("true");
    unmount();
  });
});
