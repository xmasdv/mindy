import { describe, expect, it, vi } from "vitest";
import { assessLink, createLinkGate, hostsCompatible, labelOf, shownHostFromText } from "./link-safety";

const warns = (href: string, text: string, reason?: string) => {
  const r = assessLink(href, text);
  expect(r.safe).toBe(false);
  if (!r.safe && reason) expect(r.reason).toBe(reason);
  return r;
};
const safe = (href: string, text: string) => expect(assessLink(href, text)).toEqual({ safe: true });

describe("hostsCompatible", () => {
  it("accepts equal, www and subdomain of shown", () => {
    expect(hostsCompatible("example.com", "example.com")).toBe(true);
    expect(hostsCompatible("www.example.com", "example.com")).toBe(true);
    expect(hostsCompatible("example.com", "www.example.com")).toBe(true);
    expect(hostsCompatible("example.com", "mail.example.com")).toBe(true);
    expect(hostsCompatible("EXAMPLE.com", "Mail.Example.COM")).toBe(true);
  });
  it("rejects siblings, parents and lookalikes", () => {
    expect(hostsCompatible("alice.github.io", "bob.github.io")).toBe(false);
    expect(hostsCompatible("mail.example.com", "example.com")).toBe(false);
    expect(hostsCompatible("example.com", "badexample.com")).toBe(false);
    expect(hostsCompatible("paypal.com", "paypal.com.evil.example")).toBe(false);
  });
});

describe("shownHostFromText", () => {
  it("detects urls and domains, rejects prose and files", () => {
    expect(shownHostFromText("https://PayPal.com/login")?.host).toBe("paypal.com");
    expect(shownHostFromText("www.bancogalicia.com.ar")?.host).toBe("www.bancogalicia.com.ar");
    expect(shownHostFromText("Haz clic aquí")).toBeNull();
    expect(shownHostFromText("visit example.com now")).toBeNull();
    expect(shownHostFromText("e.g.")).toBeNull();
    expect(shownHostFromText("informe.pdf")).toBeNull();
    expect(shownHostFromText("")).toBeNull();
  });
  it("strips trailing dns dot", () => {
    expect(shownHostFromText("paypal.com.")?.host).toBe("paypal.com");
  });
  it("converts unicode hosts to punycode", () => {
    expect(shownHostFromText("pаypal.com")?.host).toBe("xn--pypal-4ve.com");
    expect(shownHostFromText("bücher.example")?.host).toBe("xn--bcher-kva.example");
  });
  it("flags hidden characters", () => {
    expect(shownHostFromText("pay\u200Bpal.com")).toEqual({ host: "paypal.com", hidden: true });
    expect(shownHostFromText("paypal.com")?.hidden).toBe(false);
    expect(shownHostFromText("\u202Epaypal.com")?.hidden).toBe(true);
  });
});

describe("assessLink warnings", () => {
  it("warns on host mismatch with and without scheme", () => {
    expect(warns("https://evil.example/x", "https://paypal.com/login", "mismatch")).toMatchObject({
      realHost: "evil.example",
      shownHost: "paypal.com",
    });
    expect(warns("http://evil.example/", "www.bancogalicia.com.ar", "mismatch")).toMatchObject({
      shownHost: "www.bancogalicia.com.ar",
    });
  });
  it("warns on lookalikes and sibling tenants", () => {
    warns("https://paypal.com.evil.example/", "paypal.com", "mismatch");
    warns("https://bancogalicia.com.ar.evil.com/", "www.bancogalicia.com.ar", "mismatch");
    warns("https://evil.com.ar/", "bank.com.ar", "mismatch");
    warns("https://bob.github.io/", "alice.github.io", "mismatch");
    warns("https://example.com/", "mail.example.com", "mismatch");
  });
  it("warns on trailing-dot and unicode lookalike text", () => {
    warns("https://evil.example/", "paypal.com.", "mismatch");
    warns("https://paypal.com/", "pаypal.com", "mismatch");
  });
  it("warns on hidden characters even when hosts match", () => {
    warns("https://paypal.com/", "pay\u200Bpal.com", "hidden");
    warns("https://paypal.com/", "\uFEFFhttps://paypal.com", "hidden");
    warns("https://paypal.com/", "paypal\u00AD.com", "hidden");
  });
  it("warns on IPv4 and IPv6 literals", () => {
    warns("http://192.168.1.1/login", "Entrar", "ip");
    warns("http://[::1]/", "Entrar", "ip");
    warns("http://[2001:db8::1]:8080/", "Entrar", "ip");
  });
  it("warns on obscured numeric IPv4", () => {
    warns("http://3232235777/", "Entrar", "ip");
    warns("http://0xC0A80101/", "Entrar", "ip");
    warns("http://0300.0250.0001.0001/", "Entrar", "ip");
  });
  it("warns on userinfo faking a host", () => {
    expect(warns("http://paypal.com@evil.example/", "paypal.com", "userinfo")).toMatchObject({ realHost: "evil.example" });
    warns("https://user:pw@example.com/", "Entrar", "userinfo");
  });
  it("warns on punycode hosts", () => {
    warns("https://bücher.example/", "bücher.example", "punycode");
    warns("https://xn--pypal-4ve.com/", "Entrar", "punycode");
    warns("https://xn--pypal-4ve.com/", "paypal.com");
  });
  it("uses visible text as shownHost when not URL-like", () => {
    expect(warns("http://10.0.0.1/", "Haz clic")).toMatchObject({ shownHost: "Haz clic", realHost: "10.0.0.1" });
  });
});

describe("assessLink safe cases", () => {
  it("ignores mailto and other schemes", () => {
    safe("mailto:a@b.com", "paypal.com");
    safe("tel:+5411", "www.x.com");
  });
  it("ignores non URL-like text", () => {
    safe("https://example.com/a", "Haz clic aquí");
    safe("https://example.com/a", "");
    safe("https://example.com/a", "Descargar informe.pdf");
    safe("https://cdn.example.com/f", "informe.pdf");
  });
  it("matches same host, www and subdomain of shown", () => {
    safe("https://EXAMPLE.com/a", "Example.COM");
    safe("https://www.example.com/a", "example.com");
    safe("https://example.com/a", "https://www.example.com/page");
    safe("https://mail.example.com/", "example.com");
    safe("https://www.bancogalicia.com.ar/x", "bancogalicia.com.ar");
    safe("https://paypal.com/", "paypal.com.");
  });
  it("tolerates ports and malformed hrefs", () => {
    safe("https://example.com:8443/a", "https://example.com:8443/a");
    safe("not a url", "example.com");
  });
});

const img = (alt: string | null) => ({ getAttribute: () => alt });
const anchor = (innerText: string, alts: (string | null)[] = []) => ({
  innerText,
  querySelectorAll: () => alts.map(img),
});

describe("labelOf", () => {
  it("uses rendered text", () => expect(labelOf(anchor("  paypal.com "))).toBe("paypal.com"));
  it("falls back to alt text when no text", () => expect(labelOf(anchor("", ["paypal.com"]))).toBe("paypal.com"));
  it("uses only rendered text when present, ignoring alt", () => expect(labelOf(anchor("Ir", ["paypal.com"]))).toBe("Ir"));
  it("skips images that are not rendered", () => {
    const a = {
      innerText: "",
      querySelectorAll: () => [
        { getAttribute: () => "hidden.example" },
        { getAttribute: () => "shown.example" },
      ],
    };
    expect(labelOf(a, (i) => i.getAttribute("alt") === "shown.example")).toBe("shown.example");
    expect(labelOf(a, () => false)).toBe("");
  });
  it("joins alts of several rendered images", () => expect(labelOf(anchor("", ["a", null, " b "]))).toBe("a b"));
  it("falls back to textContent without innerText", () => {
    expect(labelOf({ textContent: " x.com ", querySelectorAll: () => [] })).toBe("x.com");
  });
  it("is empty for an image without alt", () => expect(labelOf(anchor("", [null]))).toBe(""));
  it("feeds assessLink: image-only link with deceptive alt warns", () => {
    warns("https://evil.example/", labelOf(anchor("", ["https://paypal.com"])), "mismatch");
  });
});

describe("createLinkGate", () => {
  it("does not let image metadata cancel a visible host warning", () => {
    const open = vi.fn();
    const gate = createLinkGate(open);
    gate.handle("https://destination.example", labelOf(anchor("https://shown.example", ["icon"])));
    expect(open).not.toHaveBeenCalled();
    expect(gate.pending?.realHost).toBe("destination.example");
  });
  it("checks displayed hosts whose final label has combining marks", () => {
    warns("https://destination.example", "https://example.भारत");
    warns("https://destination.example", "example.भारत");
  });

  it("checks displayed hosts with combining marks or invisible format characters", () => {
    for (const shown of ["https://cafe\u0301.example", "https://sho\u206An.example"]) {
      warns("https://destination.example", shown);
    }
  });
  it("opens safe links immediately", () => {
    const open = vi.fn();
    const g = createLinkGate(open);
    g.handle("https://example.com/", "example.com");
    expect(open).toHaveBeenCalledWith("https://example.com/");
    expect(g.pending).toBeNull();
  });
  it("does not open a deceptive link before confirmation", () => {
    const open = vi.fn();
    const g = createLinkGate(open);
    g.handle("https://evil.example/", "paypal.com");
    expect(open).not.toHaveBeenCalled();
    expect(g.pending).toMatchObject({ realHost: "evil.example", shownHost: "paypal.com" });
    g.confirm();
    expect(open).toHaveBeenCalledOnce();
    expect(open).toHaveBeenCalledWith("https://evil.example/");
    expect(g.pending).toBeNull();
  });
  it("cancel never opens", () => {
    const open = vi.fn();
    const g = createLinkGate(open);
    g.handle("https://evil.example/", "paypal.com");
    g.cancel();
    g.confirm();
    expect(open).not.toHaveBeenCalled();
  });
});
