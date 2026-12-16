// @vitest-environment happy-dom
import { cleanup, fireEvent, render } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "#lib/api";
import { resetSenderLogos } from "#lib/sender-logo.svelte";
import SenderAvatar from "./SenderAvatar.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

/** An IntersectionObserver the test drives by hand. */
let observers: { callback: IntersectionObserverCallback; element: Element | null }[] = [];
class FakeObserver {
  entry: { callback: IntersectionObserverCallback; element: Element | null };
  constructor(callback: IntersectionObserverCallback) {
    this.entry = { callback, element: null };
    observers.push(this.entry);
  }
  observe(element: Element) {
    this.entry.element = element;
  }
  disconnect() {}
  unobserve() {}
  takeRecords() { return []; }
}
const show = () => { for (const o of observers) o.callback([{ isIntersecting: true, target: o.element } as IntersectionObserverEntry], o as unknown as IntersectionObserver); };

beforeEach(() => {
  observers = [];
  vi.stubGlobal("IntersectionObserver", FakeObserver);
  resetSenderLogos();
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("the sender logo is asked for only when it can be shown", () => {
  it("asks nothing for an unverified sender, even when it is on screen", async () => {
    const ask = vi.spyOn(api, "getSenderLogo").mockResolvedValue("data:image/png;base64,AA");
    const { container } = render(SenderAvatar, { email: "a@bank.example", verified: false, label: "A", background: "gray" });
    show();
    await tick();
    expect(ask).not.toHaveBeenCalled();
    expect(container.querySelector("img")).toBeNull();
  });

  it("asks nothing for a verified sender until the row is visible, then once, by address", async () => {
    const ask = vi.spyOn(api, "getSenderLogo").mockResolvedValue("data:image/png;base64,AA");
    const { container } = render(SenderAvatar, { email: "a@bank.example", verified: true, label: "A", background: "gray" });
    await tick();
    expect(ask).not.toHaveBeenCalled();
    show();
    await vi.waitFor(() => expect(container.querySelector("img")).not.toBeNull());
    expect(ask).toHaveBeenCalledExactlyOnceWith("a@bank.example");
  });

  it("shows the initials when the backend has no logo", async () => {
    vi.spyOn(api, "getSenderLogo").mockResolvedValue(null);
    const { container } = render(SenderAvatar, { email: "a@nobrand.example", verified: true, label: "AN", background: "gray" });
    show();
    await tick();
    expect(container.textContent).toContain("AN");
  });

  it("falls back to initials if the logo image fails to load and resets on a new logo URL", async () => {
    const ask = vi.spyOn(api, "getSenderLogo").mockImplementation(async (email) =>
      email === "a@broken.example" ? "data:image/svg+xml;base64,BROKEN" : "data:image/png;base64,GOOD",
    );
    const { container, rerender } = render(SenderAvatar, { email: "a@broken.example", verified: true, label: "AB", background: "gray" });
    show();
    await vi.waitFor(() => expect(container.querySelector("img")).not.toBeNull());

    await fireEvent.error(container.querySelector("img")!);
    await tick();
    expect(container.querySelector("img")).toBeNull();
    expect(container.querySelector(".avatar")?.classList.contains("logo")).toBe(false);
    expect(container.textContent).toContain("AB");

    await rerender({ email: "b@working.example", verified: true, label: "BW", background: "gray" });
    await vi.waitFor(() => expect(container.querySelector("img")?.getAttribute("src")).toBe("data:image/png;base64,GOOD"));
    expect(container.querySelector(".avatar")?.classList.contains("logo")).toBe(true);
    expect(ask).toHaveBeenCalledTimes(2);
  });
});

describe("SenderAvatar contact photo", () => {
  const photo = "data:image/jpeg;base64,AAAA";

  it("shows the contact photo for a verified sender, before the initials", () => {
    const { container } = render(SenderAvatar, { email: "ana@acme.example", verified: true, label: "AG", background: "hsl(10 45% 42%)", photo });
    const img = container.querySelector("img.photo") as HTMLImageElement | null;
    expect(img?.getAttribute("src")).toBe(photo);
    expect(container.textContent).not.toContain("AG");
  });

  it("never shows the photo for an unverified sender: initials instead", () => {
    const { container } = render(SenderAvatar, { email: "boss@acme.example", verified: false, label: "BO", background: "hsl(10 45% 42%)", photo });
    expect(container.querySelector("img.photo")).toBeNull();
    expect(container.textContent).toContain("BO");
  });
});
