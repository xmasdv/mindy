// @vitest-environment happy-dom
import { cleanup, render } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import SenderBadge from "./SenderBadge.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

afterEach(() => {
  cleanup();
});

describe("SenderBadge", () => {
  it("renders a discreet check with a tooltip naming the authenticated domain for verified", () => {
    const { container } = render(SenderBadge, {
      props: { state: { kind: "verified", domain: "example.com" } },
    });
    const badge = container.querySelector(".sender-verified");
    expect(badge).not.toBeNull();
    expect(badge?.getAttribute("title")).toBe("Verified: example.com signed this message");
    expect(badge?.getAttribute("aria-label")).toBe("Verified: example.com signed this message");
  });

  it("renders a calm warning for unverified with or without a domain", () => {
    const withDomain = render(SenderBadge, {
      props: { state: { kind: "unverified", fromDomain: "example.com" } },
    });
    const banner = withDomain.container.querySelector(".sender-warning");
    expect(banner).not.toBeNull();
    expect(banner?.textContent).toContain("Mindy could not confirm this message comes from example.com");
    withDomain.unmount();

    const withoutDomain = render(SenderBadge, {
      props: { state: { kind: "unverified", fromDomain: null } },
    });
    expect(withoutDomain.container.querySelector(".sender-warning")?.textContent).toContain(
      "Mindy could not confirm who sent this message",
    );
  });

  it("renders via {domain} with tooltip for via state", () => {
    const { container } = render(SenderBadge, {
      props: { state: { kind: "via", fromDomain: "example.com", viaDomain: "sendgrid.net" } },
    });
    const via = container.querySelector(".sender-via");
    expect(via).not.toBeNull();
    expect(via?.textContent?.trim()).toBe("via sendgrid.net");
    expect(via?.getAttribute("title")).toBe("Sent from example.com, authenticated via sendgrid.net");
  });

  it("renders a prominent warning naming both addresses for spoofed state", () => {
    const { container } = render(SenderBadge, {
      props: { state: { kind: "spoofed", shown: "bank@bank.com", actual: "evil@x.com" } },
    });
    const alert = container.querySelector('[role="alert"]');
    expect(alert).not.toBeNull();
    expect(alert?.textContent).toContain("The name shows bank@bank.com, but the sender is evil@x.com");
  });

  it("renders nothing for unknown state or when inJunk is true", () => {
    const unknown = render(SenderBadge, { props: { state: { kind: "unknown" } } });
    expect(unknown.container.innerHTML.replace(/<!--[\s\S]*?-->/g, "").trim()).toBe("");
    unknown.unmount();

    const junk = render(SenderBadge, {
      props: { state: { kind: "verified", domain: "example.com" }, inJunk: true },
    });
    expect(junk.container.innerHTML.replace(/<!--[\s\S]*?-->/g, "").trim()).toBe("");
    junk.unmount();

    const junkSpoof = render(SenderBadge, {
      props: { state: { kind: "spoofed", shown: "bank@bank.com", actual: "evil@x.com" }, inJunk: true },
    });
    expect(junkSpoof.container.innerHTML.replace(/<!--[\s\S]*?-->/g, "").trim()).toBe("");
  });

  it("renders malicious domain and address strings as plain text, never HTML", () => {
    const xss = '<script>alert("xss")</script>';
    const unverified = render(SenderBadge, {
      props: { state: { kind: "unverified", fromDomain: xss } },
    });
    expect(unverified.container.querySelector("script")).toBeNull();
    expect(unverified.container.textContent).toContain(xss);
    unverified.unmount();

    const spoofed = render(SenderBadge, {
      props: { state: { kind: "spoofed", shown: `${xss}@bank.com`, actual: "evil@x.com" } },
    });
    expect(spoofed.container.querySelector("script")).toBeNull();
    expect(spoofed.container.textContent).toContain(`${xss}@bank.com`);
  });

  it("splits inline and banner placements when mode is specified", () => {
    const verifiedBanner = render(SenderBadge, {
      props: { state: { kind: "verified", domain: "example.com" }, mode: "banner" },
    });
    expect(verifiedBanner.container.querySelector(".sender-verified")).toBeNull();
    verifiedBanner.unmount();

    const unverifiedInline = render(SenderBadge, {
      props: { state: { kind: "unverified", fromDomain: "example.com" }, mode: "inline" },
    });
    expect(unverifiedInline.container.querySelector(".sender-warning")).toBeNull();
  });
});
