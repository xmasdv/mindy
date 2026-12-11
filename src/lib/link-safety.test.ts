import { describe, expect, it } from "vitest";
import { assessLink, hostFromText, registrable } from "./link-safety";

const warns = (href: string, text: string, reason?: string) => {
  const r = assessLink(href, text);
  expect(r.safe).toBe(false);
  if (!r.safe && reason) expect(r.reason).toBe(reason);
  return r;
};
const safe = (href: string, text: string) => expect(assessLink(href, text)).toEqual({ safe: true });

describe("registrable", () => {
  it("handles plain, ccTLD SLD and www", () => {
    expect(registrable("www.example.com")).toBe("example.com");
    expect(registrable("a.b.example.com")).toBe("example.com");
    expect(registrable("www.bancogalicia.com.ar")).toBe("bancogalicia.com.ar");
    expect(registrable("x.foo.co.uk")).toBe("foo.co.uk");
    expect(registrable("evil.com.ar")).toBe("evil.com.ar");
  });
});

describe("hostFromText", () => {
  it("detects urls and domains, rejects prose and files", () => {
    expect(hostFromText("https://PayPal.com/login")).toBe("paypal.com");
    expect(hostFromText("www.bancogalicia.com.ar")).toBe("www.bancogalicia.com.ar");
    expect(hostFromText("Haz clic aquí")).toBeNull();
    expect(hostFromText("visit example.com now")).toBeNull();
    expect(hostFromText("e.g.")).toBeNull();
    expect(hostFromText("informe.pdf")).toBeNull();
    expect(hostFromText("")).toBeNull();
  });
});

describe("assessLink warnings", () => {
  it("warns on host mismatch with scheme", () => {
    const r = warns("https://evil.example/x", "https://paypal.com/login", "mismatch");
    expect(r).toMatchObject({ realHost: "evil.example", shownHost: "paypal.com" });
  });
  it("warns on host mismatch without scheme", () => {
    const r = warns("http://evil.example/", "www.bancogalicia.com.ar", "mismatch");
    expect(r).toMatchObject({ realHost: "evil.example", shownHost: "www.bancogalicia.com.ar" });
  });
  it("warns on lookalike registrable part", () => {
    warns("https://paypal.com.evil.example/", "paypal.com", "mismatch");
    warns("https://bancogalicia.com.ar.evil.com/", "www.bancogalicia.com.ar", "mismatch");
    warns("https://evil.com.ar/", "bank.com.ar", "mismatch");
  });
  it("is case-insensitive about hosts", () => {
    safe("https://EXAMPLE.com/a", "Example.COM");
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
    const r = warns("http://paypal.com@evil.example/", "paypal.com", "userinfo");
    expect(r).toMatchObject({ realHost: "evil.example" });
    warns("https://user:pw@example.com/", "Entrar", "userinfo");
  });
  it("warns on punycode hosts", () => {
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
  it("matches hosts ignoring www and subdomains", () => {
    safe("https://www.example.com/a", "example.com");
    safe("https://example.com/a", "https://www.example.com/page");
    safe("https://mail.example.com/", "example.com");
    safe("https://www.bancogalicia.com.ar/x", "bancogalicia.com.ar");
  });
  it("tolerates ports and malformed hrefs", () => {
    safe("https://example.com:8443/a", "https://example.com:8443/a");
    safe("not a url", "example.com");
  });
});
