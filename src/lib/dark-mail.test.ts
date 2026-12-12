// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import {
  DARK_MAIL_PALETTE,
  adaptBackgroundColor,
  adaptDarkMailHtml,
  adaptLightMailHtml,
  adaptTextColor,
  compositeOver,
  contrastRatio,
  hasNativeDarkMode,
  parseCssColor,
  relativeLuminance,
  type Rgb,
} from "./dark-mail";
import { buildMailCorpus } from "./dark-mail.fixtures";

const CANVAS = parseCssColor(DARK_MAIL_PALETTE.canvas)!;
const DEFAULT_TEXT = parseCssColor(DARK_MAIL_PALETTE.textPrimary)!;
const DEFAULT_LINK = parseCssColor(DARK_MAIL_PALETTE.link)!;

/** Walk an adapted DOM fragment and audit every visible text-bearing element's contrast ratio. */
function auditAdaptedContrast(html: string) {
  const doc = new DOMParser().parseFromString(`<!doctype html><html><body>${html}</body></html>`, "text/html");
  const failures: string[] = [];

  function extractInlineBg(el: Element): Rgb | null {
    const style = el.getAttribute("style") ?? "";
    const bgMatch = style.match(/(?:^|;)\s*background(?:-color)?\s*:\s*([^;]+)/i);
    if (bgMatch) {
      const val = bgMatch[1].replace(/\s*!important$/i, "").trim();
      const token = val.match(/(#[0-9a-fA-F]{3,8}\b|\b(?:rgba?|hsla?)\([^)]*\))/);
      const parsed = parseCssColor(token ? token[1] : val);
      if (parsed && parsed.a > 0) return parsed;
    }
    const attr = el.getAttribute("bgcolor");
    if (attr) {
      const parsed = parseCssColor(attr);
      if (parsed && parsed.a > 0) return parsed;
    }
    return null;
  }

  function extractInlineFg(el: Element): Rgb | null {
    const style = el.getAttribute("style") ?? "";
    const fgMatch = style.match(/(?:^|;)\s*color\s*:\s*([^;]+)/i);
    if (fgMatch) {
      const val = fgMatch[1].replace(/\s*!important$/i, "").trim();
      const parsed = parseCssColor(val);
      if (parsed && parsed.a > 0) return parsed;
    }
    const attr = el.getAttribute("color");
    if (attr) {
      const parsed = parseCssColor(attr);
      if (parsed && parsed.a > 0) return parsed;
    }
    return null;
  }

  function isHidden(el: Element): boolean {
    const style = (el.getAttribute("style") ?? "").toLowerCase();
    return (
      /display\s*:\s*none/.test(style) ||
      /visibility\s*:\s*hidden/.test(style) ||
      /opacity\s*:\s*0(?:\.0+)?(?:\s|;|$)/.test(style)
    );
  }

  function walk(el: Element, parentBg: Rgb, parentFg: Rgb) {
    if (el.tagName === "STYLE" || el.tagName === "IMG" || isHidden(el)) return;
    const ownBg = extractInlineBg(el);
    const bg = ownBg ? compositeOver(ownBg, parentBg) : parentBg;
    const ownFg = extractInlineFg(el);
    const fg = ownFg ? compositeOver(ownFg, bg) : el.tagName === "A" ? DEFAULT_LINK : parentFg;

    const directText = Array.from(el.childNodes)
      .filter((n) => n.nodeType === 3)
      .map((n) => n.textContent?.trim() ?? "")
      .join("");

    if (directText.length > 0) {
      const ratio = contrastRatio(fg, bg);
      if (ratio < 4.5) {
        failures.push(`<${el.tagName.toLowerCase()}> "${directText.slice(0, 30)}" ratio=${ratio.toFixed(2)}`);
      }
    }

    for (const child of Array.from(el.children)) {
      walk(child, bg, fg);
    }
  }

  for (const child of Array.from(doc.body.children)) {
    walk(child, CANVAS, DEFAULT_TEXT);
  }
  return { doc, failures };
}

describe("colour math and WCAG AA adaptation", () => {
  it("parses hex, rgb, rgba, hsl, and named colours", () => {
    expect(parseCssColor("#fff")).toEqual({ r: 255, g: 255, b: 255, a: 1 });
    expect(parseCssColor("#0f1828")).toEqual({ r: 15, g: 24, b: 40, a: 1 });
    expect(parseCssColor("rgb(17, 24, 39)")).toEqual({ r: 17, g: 24, b: 39, a: 1 });
    expect(parseCssColor("rgba(0, 0, 0, 0.5)")).toEqual({ r: 0, g: 0, b: 0, a: 0.5 });
    expect(parseCssColor("hsl(210, 50%, 50%)")).toEqual({ r: 64, g: 127, b: 191, a: 1 });
    expect(parseCssColor("navy")).toEqual({ r: 0, g: 0, b: 128, a: 1 });
    expect(parseCssColor("transparent")).toEqual({ r: 0, g: 0, b: 0, a: 0 });
  });

  it("preserves already-dark surfaces and lifts low-contrast grey text to WCAG AA", () => {
    const darkBg = parseCssColor("#1a202c")!;
    expect(adaptBackgroundColor(darkBg)).toEqual(darkBg);

    const lowGrey = parseCssColor("#999999")!;
    const adapted = adaptTextColor(lowGrey, CANVAS);
    expect(contrastRatio(adapted, CANVAS)).toBeGreaterThanOrEqual(4.5);
  });

  it("keeps white text on blue CTA buttons and dark text on yellow brand headers", () => {
    const blueBtn = parseCssColor("#2563eb")!;
    const keptBlue = adaptBackgroundColor(blueBtn, { isButton: true });
    expect(keptBlue).toEqual(blueBtn);
    expect(adaptTextColor(parseCssColor("#ffffff")!, keptBlue)).toEqual(parseCssColor("#ffffff"));

    const yellowHeader = parseCssColor("#ffe600")!;
    const keptYellow = adaptBackgroundColor(yellowHeader);
    expect(keptYellow).toEqual(yellowHeader);
    const darkText = parseCssColor("#333333")!;
    expect(adaptTextColor(darkText, keptYellow)).toEqual(darkText);
    expect(contrastRatio(darkText, keptYellow)).toBeGreaterThan(9.5);
  });
});

describe("14-case sanitized email corpus", () => {
  const corpus = buildMailCorpus();

  it("contains all 14 distinct cases including the two repository fixtures", () => {
    expect(corpus).toHaveLength(14);
    expect(corpus[5].name).toBe("github-notifications-fixture");
    expect(corpus[5].html.length).toBeGreaterThan(500);
    expect(corpus[6].name).toBe("existing-newsletter-fixture");
    expect(corpus[6].html.length).toBeGreaterThan(500);
  });

  for (const fixture of corpus) {
    it(`case #${fixture.id} (${fixture.name}): readable WCAG AA contrast, images untouched, nothing invisible`, () => {
      const beforeDoc = new DOMParser().parseFromString(`<!doctype html><html><body>${fixture.html}</body></html>`, "text/html");
      const beforeImgs = Array.from(beforeDoc.querySelectorAll("img")).map((img) => ({
        src: img.getAttribute("src"),
        alt: img.getAttribute("alt"),
        width: img.getAttribute("width"),
        height: img.getAttribute("height"),
      }));

      const adapted = adaptDarkMailHtml(fixture.html);

      if (fixture.nativeDark) {
        expect(hasNativeDarkMode(fixture.html)).toBe(true);
        // Native dark-mode emails unwrap their own dark stylesheet so it applies regardless of OS scheme.
        expect(adapted).toContain("#161b22");
        expect(adapted).toContain("#f0f6fc");
        expect(adapted).not.toMatch(/\.box\s*\{\s*background-color:\s*#ffffff/i);
        return;
      }

      const { doc, failures } = auditAdaptedContrast(adapted);
      expect(failures, `contrast failures in ${fixture.name}`).toEqual([]);

      // Images must never have their src, dimensions, or CSS filters altered.
      const afterImgs = Array.from(doc.querySelectorAll("img"));
      expect(afterImgs).toHaveLength(beforeImgs.length);
      afterImgs.forEach((img, i) => {
        expect(img.getAttribute("src")).toBe(beforeImgs[i].src);
        expect(img.getAttribute("alt")).toBe(beforeImgs[i].alt);
        expect(img.getAttribute("width")).toBe(beforeImgs[i].width);
        expect(img.getAttribute("height")).toBe(beforeImgs[i].height);
        expect((img.getAttribute("style") ?? "").toLowerCase()).not.toContain("filter");
      });
    });
  }

  it("case #4: white card on light-grey wrapper preserves surface separation", () => {
    const adapted = adaptDarkMailHtml(corpus[3].html);
    const doc = new DOMParser().parseFromString(`<!doctype html><html><body>${adapted}</body></html>`, "text/html");
    const tables = Array.from(doc.querySelectorAll("table"));
    const outerBg = parseCssColor(tables[0].getAttribute("bgcolor") ?? "")!;
    const cardBg = parseCssColor(tables[1].getAttribute("bgcolor") ?? "")!;
    expect(relativeLuminance(outerBg)).toBeLessThan(0.05);
    expect(relativeLuminance(cardBg)).toBeLessThan(0.05);
    expect(outerBg).not.toEqual(cardBg);
  });

  it("case #5: LinkedIn hidden preheader stays hidden and circular avatar gets no white backing", () => {
    const adapted = adaptDarkMailHtml(corpus[4].html);
    const doc = new DOMParser().parseFromString(`<!doctype html><html><body>${adapted}</body></html>`, "text/html");
    const preheader = doc.querySelector("div")!;
    const preStyle = (preheader.getAttribute("style") ?? "").toLowerCase();
    expect(preStyle).toContain("max-width: 0");
    expect(preStyle).toContain("overflow: hidden");
    expect(preStyle).toContain("opacity: 0");
    expect(preStyle).toContain("visibility: hidden");
    const avatar = doc.querySelector("img")!;
    expect((avatar.getAttribute("style") ?? "").toLowerCase()).not.toContain("background-color");
  });

  it("case #8: yellow Mercado Pago header keeps brand colour with dark text and blue CTA stays blue", () => {
    const adapted = adaptDarkMailHtml(corpus[7].html);
    const doc = new DOMParser().parseFromString(`<!doctype html><html><body>${adapted}</body></html>`, "text/html");
    const header = doc.querySelector("td")!;
    expect(header.getAttribute("bgcolor")).toBe("#ffe600");
    const cta = doc.querySelector('a[href="https://mp.example/receipt"]')!;
    const ctaStyle = (cta.getAttribute("style") ?? "").toLowerCase();
    const bgHex = ctaStyle.match(/background-color:\s*(#[0-9a-f]{6})/)![1];
    const bgRgb = parseCssColor(bgHex)!;
    // Remains distinctly blue (b dominant) while achieving WCAG AA >= 4.5:1 against white text.
    expect(bgRgb.b).toBeGreaterThan(bgRgb.r + 80);
    expect(ctaStyle).toContain("#ffffff");
    expect(contrastRatio({ r: 255, g: 255, b: 255 }, bgRgb)).toBeGreaterThanOrEqual(4.5);
  });

  it("case #9: transparent PNG/SVG logos get a light backing plate while JPEG photo stays untouched", () => {
    const adapted = adaptDarkMailHtml(corpus[8].html);
    const doc = new DOMParser().parseFromString(`<!doctype html><html><body>${adapted}</body></html>`, "text/html");
    const [svgLogo, pngLogo, photo] = Array.from(doc.querySelectorAll("img"));
    expect((svgLogo.getAttribute("style") ?? "").toLowerCase()).toContain(DARK_MAIL_PALETTE.logoPlate);
    expect((pngLogo.getAttribute("style") ?? "").toLowerCase()).toContain(DARK_MAIL_PALETTE.logoPlate);
    expect((photo.getAttribute("style") ?? "").toLowerCase()).not.toContain("background");
  });

  it("case #10: gradient and background image url() are preserved while light stops become dark", () => {
    const adapted = adaptDarkMailHtml(corpus[9].html);
    expect(adapted).toContain("linear-gradient(");
    expect(adapted).not.toContain("#ffffff");
    expect(adapted).toContain("url(https://cdn.example/pattern.png)");
  });

  it("case #11: already-dark section keeps its dark background and light text unchanged", () => {
    const adapted = adaptDarkMailHtml(corpus[10].html);
    const doc = new DOMParser().parseFromString(`<!doctype html><html><body>${adapted}</body></html>`, "text/html");
    const darkSection = doc.querySelectorAll("div")[1];
    expect((darkSection.getAttribute("style") ?? "").toLowerCase()).toContain("#1a202c");
    expect((darkSection.querySelector("p")?.getAttribute("style") ?? "").toLowerCase()).toContain("#e2e8f0");
  });

  it("case #13: Outlook MsoNormal <style> rules adapt light backgrounds and black text to dark mode", () => {
    const adapted = adaptDarkMailHtml(corpus[12].html);
    const doc = new DOMParser().parseFromString(`<!doctype html><html><head></head><body>${adapted}</body></html>`, "text/html");
    const css = (doc.querySelector("style")?.textContent ?? "").toLowerCase();
    expect(css).not.toContain("#ffffff");
    expect(css).not.toContain("#000000");
    expect(css).toContain(DARK_MAIL_PALETTE.canvas);
  });

  it("case #14: very wide fixed table widths remain intact for horizontal scrolling", () => {
    const adapted = adaptDarkMailHtml(corpus[13].html);
    expect(adapted).toContain('width="1280"');
    expect(adapted).toContain("width: 1280px");
  });
});

describe("S5 stylesheet, native dark detection, and hierarchy regressions", () => {
  it("maps near-black body text to crisp primary light text and keeps it brighter than muted grey footnotes", () => {
    const headline = adaptTextColor(parseCssColor("#000000")!, CANVAS);
    const body = adaptTextColor(parseCssColor("#222222")!, CANVAS);
    const muted = adaptTextColor(parseCssColor("#999999")!, CANVAS);

    expect(contrastRatio(headline, CANVAS)).toBeGreaterThanOrEqual(10);
    expect(contrastRatio(body, CANVAS)).toBeGreaterThanOrEqual(9);
    expect(relativeLuminance(headline)).toBeGreaterThan(relativeLuminance(muted));
    expect(relativeLuminance(body)).toBeGreaterThan(relativeLuminance(muted));
  });

  it("adapts @media (max-width: ...) blocks preceded by rules or whitespace without leaving #ffffff backgrounds", () => {
    const sanitized =
      '<style>.header { background-color: #ffffff; color: #111111 } @media (max-width: 600px) { .card { background-color: #ffffff; color: #111111 } .sub { background-color: #f3f4f6; color: #222222 } } .footer { background-color: #ffffff; color: #333333 }</style><div class="card">Responsive card</div>';
    const out = adaptDarkMailHtml(sanitized);

    expect(out).not.toContain("#ffffff");
    expect((out.match(/\{/g) ?? []).length).toBe((out.match(/\}/g) ?? []).length);
  });

  it("ignores @media (prefers-color-scheme: dark) mentioned in message body text", () => {
    const html =
      '<style>.card { background-color: #ffffff }</style><div class="card"><p>Use <code>@media (prefers-color-scheme: dark) { .box { color: #eee } }</code> in CSS.</p></div>';

    expect(hasNativeDarkMode(html)).toBe(false);
    expect(adaptDarkMailHtml(html)).not.toContain("background-color: #ffffff");
  });

  it("activates native @media (prefers-color-scheme: dark) rules in dark mode without relying on OS prefers-color-scheme", () => {
    const native =
      '<style>.box { background-color: #ffffff; color: #111111 } @media (prefers-color-scheme: dark) { .box { background-color: #161b22; color: #f0f6fc } }</style><div class="box">Native</div>';
    const out = adaptDarkMailHtml(native);

    expect(out).toContain("#161b22");
    expect(out).toContain("#f0f6fc");
    expect(out).not.toMatch(/\.box\s*\{\s*background-color:\s*#ffffff/i);
  });

  it("neutralizes @media (prefers-color-scheme: dark) in light/original mode while keeping non-native-dark HTML byte-identical", () => {
    const plain = '<div style="background-color:#ffffff;color:#111111">Plain mail</div>';
    expect(adaptLightMailHtml(plain)).toBe(plain);

    const native =
      '<style>.box { background-color: #ffffff; color: #111111 } @media (prefers-color-scheme: dark) { .box { background-color: #161b22; color: #f0f6fc } }</style><div class="box">Native</div>';
    const lightOut = adaptLightMailHtml(native);
    expect(lightOut).toContain("background-color: #ffffff");
    expect(lightOut).not.toContain("#161b22");
    expect(lightOut).not.toContain("prefers-color-scheme: dark");
  });
});
