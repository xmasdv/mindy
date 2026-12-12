/**
 * Pure dark-mode colour adaptation for already-sanitized email HTML.
 *
 * Runs in the parent before building the sandboxed iframe's `srcdoc` (no scripts in the frame,
 * no CSP changes, no flash of white). Light themes and "Show original colours" bypass this
 * module completely so their rendered output stays byte-identical.
 */

export interface Rgb {
  r: number;
  g: number;
  b: number;
  a: number;
}

/** Dark theme base palette matching Mindy's `[data-theme="dark"]` tokens in `src/app.css`. */
export const DARK_MAIL_PALETTE = {
  canvas: "#0f1828",
  sunken: "#0a1220",
  subtle: "#121d30",
  raised: "#172338",
  textPrimary: "#e6ebf2",
  textSecondary: "#a0aec2",
  link: "#3cc9c7",
  borderSubtle: "#1c2840",
  borderDefault: "#27354f",
  logoPlate: "#f1f5f9",
} as const;

const CANVAS_RGB: Rgb = { r: 15, g: 24, b: 40, a: 1 };
const SUNKEN_RGB: Rgb = { r: 10, g: 18, b: 32, a: 1 };
const SUBTLE_RGB: Rgb = { r: 18, g: 29, b: 48, a: 1 };
const RAISED_RGB: Rgb = { r: 23, g: 35, b: 56, a: 1 };
const TEXT_PRIMARY_RGB: Rgb = { r: 230, g: 235, b: 242, a: 1 };
const DARK_LINK_RGB: Rgb = { r: 60, g: 201, b: 199, a: 1 };

const NAMED_COLOURS: Record<string, string> = {
  aliceblue: "#f0f8ff", antiquewhite: "#faebd7", aqua: "#00ffff", aquamarine: "#7fffd4",
  azure: "#f0ffff", beige: "#f5f5dc", bisque: "#ffe4c4", black: "#000000",
  blanchedalmond: "#ffebcd", blue: "#0000ff", blueviolet: "#8a2be2", brown: "#a52a2a",
  burlywood: "#deb887", cadetblue: "#5f9ea0", chartreuse: "#7fff00", chocolate: "#d2691e",
  coral: "#ff7f50", cornflowerblue: "#6495ed", cornsilk: "#fff8dc", crimson: "#dc143c",
  cyan: "#00ffff", darkblue: "#00008b", darkcyan: "#008b8b", darkgoldenrod: "#b8860b",
  darkgray: "#a9a9a9", darkgreen: "#006400", darkgrey: "#a9a9a9", darkkhaki: "#bdb76b",
  darkmagenta: "#8b008b", darkolivegreen: "#556b2f", darkorange: "#ff8c00", darkorchid: "#9932cc",
  darkred: "#8b0000", darksalmon: "#e9967a", darkseagreen: "#8fbc8f", darkslateblue: "#483d8b",
  darkslategray: "#2f4f4f", darkslategrey: "#2f4f4f", darkturquoise: "#00ced1", darkviolet: "#9400d3",
  deeppink: "#ff1493", deepskyblue: "#00bfff", dimgray: "#696969", dimgrey: "#696969",
  dodgerblue: "#1e90ff", firebrick: "#b22222", floralwhite: "#fffaf0", forestgreen: "#228b22",
  fuchsia: "#ff00ff", gainsboro: "#dcdcdc", ghostwhite: "#f8f8ff", gold: "#ffd700",
  goldenrod: "#daa520", gray: "#808080", green: "#008000", greenyellow: "#adff2f",
  grey: "#808080", honeydew: "#f0fff0", hotpink: "#ff69b4", indianred: "#cd5c5c",
  indigo: "#4b0082", ivory: "#fffff0", khaki: "#f0e68c", lavender: "#e6e6fa",
  lavenderblush: "#fff0f5", lawngreen: "#7cfc00", lemonchiffon: "#fffacd", lightblue: "#add8e6",
  lightcoral: "#f08080", lightcyan: "#e0ffff", lightgoldenrodyellow: "#fafad2", lightgray: "#d3d3d3",
  lightgreen: "#90ee90", lightgrey: "#d3d3d3", lightpink: "#ffb6c1", lightsalmon: "#ffa07a",
  lightseagreen: "#20b2aa", lightskyblue: "#87cefa", lightslategray: "#778899", lightslategrey: "#778899",
  lightsteelblue: "#b0c4de", lightyellow: "#ffffe0", lime: "#00ff00", limegreen: "#32cd32",
  linen: "#faf0e6", magenta: "#ff00ff", maroon: "#800000", mediumaquamarine: "#66cdaa",
  mediumblue: "#0000cd", mediumorchid: "#ba55d3", mediumpurple: "#9370db", mediumseagreen: "#3cb371",
  mediumslateblue: "#7b68ee", mediumspringgreen: "#00fa9a", mediumturquoise: "#48d1cc",
  mediumvioletred: "#c71585", midnightblue: "#191970", mintcream: "#f5fffa", mistyrose: "#ffe4e1",
  moccasin: "#ffe4b5", navajowhite: "#ffdead", navy: "#000080", oldlace: "#fdf5e6",
  olive: "#808000", olivedrab: "#6b8e23", orange: "#ffa500", orangered: "#ff4500",
  orchid: "#da70d6", palegoldenrod: "#eee8aa", palegreen: "#98fb98", paleturquoise: "#afeeee",
  palevioletred: "#db7093", papayawhip: "#ffefd5", peachpuff: "#ffdab9", peru: "#cd853f",
  pink: "#ffc0cb", plum: "#dda0dd", powderblue: "#b0e0e6", purple: "#800080",
  rebeccapurple: "#663399", red: "#ff0000", rosybrown: "#bc8f8f", royalblue: "#4169e1",
  saddlebrown: "#8b4513", salmon: "#fa8072", sandybrown: "#f4a460", seagreen: "#2e8b57",
  seashell: "#fff5ee", sienna: "#a0522d", silver: "#c0c0c0", skyblue: "#87ceeb",
  slateblue: "#6a5acd", slategray: "#708090", slategrey: "#708090", snow: "#fffafa",
  springgreen: "#00ff7f", steelblue: "#4682b4", tan: "#d2b48c", teal: "#008080",
  thistle: "#d8bfd8", tomato: "#ff6347", turquoise: "#40e0d0", violet: "#ee82ee",
  wheat: "#f5deb3", white: "#ffffff", whitesmoke: "#f5f5f5", yellow: "#ffff00",
  yellowgreen: "#9acd32",
};

const clamp = (n: number, min: number, max: number) => Math.min(max, Math.max(min, n));

/** Parse hex, rgb/rgba, hsl/hsla or CSS named colour into RGBA (0-255, alpha 0-1). */
export function parseCssColor(raw: string): Rgb | null {
  const s = raw.trim().toLowerCase();
  if (!s || s === "inherit" || s === "initial" || s === "unset" || s === "currentcolor" || s === "none") return null;
  if (s === "transparent") return { r: 0, g: 0, b: 0, a: 0 };

  const named = NAMED_COLOURS[s];
  if (named) return parseCssColor(named);

  const hex = s.match(/^#([0-9a-f]{3}|[0-9a-f]{4}|[0-9a-f]{6}|[0-9a-f]{8})$/);
  if (hex) {
    const h = hex[1];
    if (h.length === 3 || h.length === 4) {
      const r = parseInt(h[0] + h[0], 16);
      const g = parseInt(h[1] + h[1], 16);
      const b = parseInt(h[2] + h[2], 16);
      const a = h.length === 4 ? parseInt(h[3] + h[3], 16) / 255 : 1;
      return { r, g, b, a };
    }
    const r = parseInt(h.slice(0, 2), 16);
    const g = parseInt(h.slice(2, 4), 16);
    const b = parseInt(h.slice(4, 6), 16);
    const a = h.length === 8 ? parseInt(h.slice(6, 8), 16) / 255 : 1;
    return { r, g, b, a };
  }

  const rgbMatch = s.match(/^rgba?\(\s*([^)]+)\s*\)$/);
  if (rgbMatch) {
    const parts = rgbMatch[1].replace(/\s*\/\s*/, " ").split(/[\s,]+/).filter(Boolean);
    if (parts.length < 3 || parts.length > 4) return null;
    const ch = parts.slice(0, 3).map((p) => {
      const n = p.endsWith("%") ? (parseFloat(p) / 100) * 255 : parseFloat(p);
      return Number.isFinite(n) ? clamp(Math.round(n), 0, 255) : NaN;
    });
    if (ch.some(Number.isNaN)) return null;
    let a = 1;
    if (parts.length === 4) {
      const rawA = parts[3].endsWith("%") ? parseFloat(parts[3]) / 100 : parseFloat(parts[3]);
      if (!Number.isFinite(rawA)) return null;
      a = clamp(rawA, 0, 1);
    }
    return { r: ch[0], g: ch[1], b: ch[2], a };
  }

  const hslMatch = s.match(/^hsla?\(\s*([^)]+)\s*\)$/);
  if (hslMatch) {
    const parts = hslMatch[1].replace(/\s*\/\s*/, " ").split(/[\s,]+/).filter(Boolean);
    if (parts.length < 3 || parts.length > 4) return null;
    const h = parseFloat(parts[0]);
    const sat = parseFloat(parts[1]) / 100;
    const lit = parseFloat(parts[2]) / 100;
    if (![h, sat, lit].every(Number.isFinite)) return null;
    let a = 1;
    if (parts.length === 4) {
      const rawA = parts[3].endsWith("%") ? parseFloat(parts[3]) / 100 : parseFloat(parts[3]);
      if (!Number.isFinite(rawA)) return null;
      a = clamp(rawA, 0, 1);
    }
    const { r, g, b } = hslToRgb(((h % 360) + 360) % 360, clamp(sat, 0, 1), clamp(lit, 0, 1));
    return { r, g, b, a };
  }

  return null;
}

export function formatRgb(c: Rgb): string {
  const r = clamp(Math.round(c.r), 0, 255);
  const g = clamp(Math.round(c.g), 0, 255);
  const b = clamp(Math.round(c.b), 0, 255);
  if (c.a >= 0.999) {
    return `#${r.toString(16).padStart(2, "0")}${g.toString(16).padStart(2, "0")}${b.toString(16).padStart(2, "0")}`;
  }
  return `rgba(${r}, ${g}, ${b}, ${Number(c.a.toFixed(3))})`;
}

export function rgbToHsl(r: number, g: number, b: number): { h: number; s: number; l: number } {
  const rn = r / 255;
  const gn = g / 255;
  const bn = b / 255;
  const max = Math.max(rn, gn, bn);
  const min = Math.min(rn, gn, bn);
  const d = max - min;
  const l = (max + min) / 2;
  if (d === 0) return { h: 0, s: 0, l };
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
  let h = 0;
  if (max === rn) h = ((gn - bn) / d + (gn < bn ? 6 : 0)) * 60;
  else if (max === gn) h = ((bn - rn) / d + 2) * 60;
  else h = ((rn - gn) / d + 4) * 60;
  return { h, s, l };
}

export function hslToRgb(h: number, s: number, l: number): { r: number; g: number; b: number } {
  if (s === 0) {
    const v = Math.round(l * 255);
    return { r: v, g: v, b: v };
  }
  const q = l < 0.5 ? l * (1 + s) : l + s - l * s;
  const p = 2 * l - q;
  const hue2rgb = (t: number) => {
    const tt = t < 0 ? t + 1 : t > 1 ? t - 1 : t;
    if (tt < 1 / 6) return p + (q - p) * 6 * tt;
    if (tt < 1 / 2) return q;
    if (tt < 2 / 3) return p + (q - p) * (2 / 3 - tt) * 6;
    return p;
  };
  const hk = h / 360;
  return {
    r: Math.round(hue2rgb(hk + 1 / 3) * 255),
    g: Math.round(hue2rgb(hk) * 255),
    b: Math.round(hue2rgb(hk - 1 / 3) * 255),
  };
}

/** WCAG 2.1 relative luminance (0 = black, 1 = white). */
export function relativeLuminance(c: Pick<Rgb, "r" | "g" | "b">): number {
  const lin = (v: number) => {
    const n = v / 255;
    return n <= 0.03928 ? n / 12.92 : ((n + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b);
}

/** WCAG 2.1 contrast ratio (1..21). */
export function contrastRatio(a: Pick<Rgb, "r" | "g" | "b">, b: Pick<Rgb, "r" | "g" | "b">): number {
  const la = relativeLuminance(a);
  const lb = relativeLuminance(b);
  const hi = Math.max(la, lb);
  const lo = Math.min(la, lb);
  return (hi + 0.05) / (lo + 0.05);
}

/** Alpha-blend `fg` over opaque `bg`. */
export function compositeOver(fg: Rgb, bg: Rgb): Rgb {
  if (fg.a >= 0.999) return { ...fg, a: 1 };
  const a = clamp(fg.a, 0, 1);
  return {
    r: Math.round(fg.r * a + bg.r * (1 - a)),
    g: Math.round(fg.g * a + bg.g * (1 - a)),
    b: Math.round(fg.b * a + bg.b * (1 - a)),
    a: 1,
  };
}

const DARK_MEDIA_RE = /@media\b[^{]*prefers-color-scheme\s*:\s*dark/i;
const LIGHT_MEDIA_RE = /@media\b[^{]*prefers-color-scheme\s*:\s*light/i;

function extractStyleTexts(html: string): string[] {
  if (typeof DOMParser !== "undefined") {
    const doc = new DOMParser().parseFromString(`<!doctype html><html><head></head><body>${html}</body></html>`, "text/html");
    return [
      ...Array.from(doc.head.querySelectorAll("style")),
      ...Array.from(doc.body.querySelectorAll("style")),
    ].map((el) => el.textContent ?? "");
  }
  return [...html.matchAll(/<style\b[^>]*>([\s\S]*?)<\/style>/gi)].map((m) => m[1]);
}

/** True when a `<style>` block in `html` declares a `@media (prefers-color-scheme: dark)` rule (never matches body text). */
export function hasNativeDarkMode(html: string): boolean {
  return extractStyleTexts(html).some((css) => DARK_MEDIA_RE.test(css));
}

/**
 * Adapt a background colour for dark mode.
 *
 * - Already-dark backgrounds are preserved.
 * - Saturated brand buttons/headers (e.g. blue CTA, yellow brand header) stay recognizable.
 * - Light neutral surfaces map onto Mindy's dark elevation ramp (sunken/canvas/raised) so
 *   white cards over light-grey page backgrounds keep visual depth.
 * - Light pastel tints become rich dark tints of the same hue.
 */
export function adaptBackgroundColor(
  c: Rgb,
  opts: { isButton?: boolean; parentBg?: Rgb; depth?: number } = {},
): Rgb {
  if (c.a === 0) return c;
  const { h, s, l } = rgbToHsl(c.r, c.g, c.b);

  // Already dark: keep as-is.
  if (l <= 0.32) return c;

  // Saturated brand CTA buttons stay vivid and recognizable; if light text over them would
  // fall short of WCAG AA (e.g. GitHub #2da44e or Mercado Pago #3483fa), deepen lightness
  // minimally while keeping the brand hue so white text hits >= 4.5:1.
  if (opts.isButton && s >= 0.35 && l <= 0.72) {
    const white = { r: 255, g: 255, b: 255 };
    if (contrastRatio(white, c) >= 4.5) return c;
    let lo = 0.12;
    let hi = l;
    let best = c;
    for (let step = 0; step < 12; step++) {
      const mid = (lo + hi) / 2;
      const cand = { ...hslToRgb(h, s, mid), a: c.a };
      if (contrastRatio(white, cand) >= 4.55) {
        best = cand;
        lo = mid;
      } else {
        hi = mid;
      }
    }
    return best;
  }

  // Saturated medium-to-bright brand banners/headers (e.g. yellow #ffe600 or strong blue/green)
  // keep their brand identity; text contrast over them is enforced separately by adaptTextColor.
  if (s >= 0.65 && l <= 0.62) return c;

  // Light neutral surfaces (white, off-white, light grey): map to Mindy's dark surface ladder.
  if (s < 0.16 && l >= 0.72) {
    const parentLum = opts.parentBg ? relativeLuminance(opts.parentBg) : 0;
    // White card nested on a dark/sunken outer wrapper becomes raised surface for card separation.
    if (l >= 0.96) {
      const target = (opts.depth ?? 0) > 0 && parentLum <= 0.025 ? RAISED_RGB : CANVAS_RGB;
      return { ...target, a: c.a };
    }
    if (l >= 0.88) {
      const target = (opts.depth ?? 0) === 0 ? SUNKEN_RGB : SUBTLE_RGB;
      return { ...target, a: c.a };
    }
    return { ...RAISED_RGB, a: c.a };
  }

  // Mid-grey neutral backgrounds (0.32 < l < 0.72, low saturation): step down cleanly.
  if (s < 0.16) {
    const mappedL = clamp(0.14 + (1 - l) * 0.18, 0.14, 0.28);
    return { ...hslToRgb(218, 0.24, mappedL), a: c.a };
  }

  // Light pastel / tinted backgrounds (e.g. light blue info box, pale yellow notice): dark tint of same hue.
  if (l > 0.62) {
    const mappedL = clamp(0.16 + (1 - l) * 0.25, 0.15, 0.26);
    const mappedS = clamp(s * 0.55, 0.2, 0.52);
    return { ...hslToRgb(h, mappedS, mappedL), a: c.a };
  }

  // Medium saturated backgrounds: slightly deepen if needed so white text stays crisp.
  const mappedL = clamp(l * 0.58, 0.18, 0.36);
  return { ...hslToRgb(h, clamp(s * 0.85, 0.25, 0.8), mappedL), a: c.a };
}

/** Adapt border colours so light borders become subtle dark borders rather than glaring white lines. */
export function adaptBorderColor(c: Rgb): Rgb {
  if (c.a === 0) return c;
  const { h, s, l } = rgbToHsl(c.r, c.g, c.b);
  if (l <= 0.42) return c;
  if (s < 0.18) {
    const mappedL = clamp(0.22 + (1 - l) * 0.18, 0.2, 0.36);
    return { ...hslToRgb(218, 0.3, mappedL), a: c.a };
  }
  const mappedL = clamp(0.32 + (1 - l) * 0.2, 0.28, 0.48);
  return { ...hslToRgb(h, clamp(s * 0.7, 0.2, 0.7), mappedL), a: c.a };
}

/**
 * Guarantee WCAG AA contrast (>= 4.5:1) for text `fg` over `bg` while preserving hue
 * (blue links stay blue/cyan, red errors stay coral/red, muted greys stay softly muted).
 */
export function adaptTextColor(
  fg: Rgb,
  bg: Rgb,
  opts: { minContrast?: number; isLink?: boolean } = {},
): Rgb {
  if (fg.a === 0) return fg;
  const targetRatio = opts.minContrast ?? 4.5;
  const effectiveFg = compositeOver(fg, bg);
  const bgLum = relativeLuminance(bg);
  const wantLight = bgLum < 0.35;
  const { h, s, l } = rgbToHsl(fg.r, fg.g, fg.b);

  // Neutral dark text on dark surfaces: invert lightness onto Mindy's text hierarchy ramp so
  // #000/#111 headlines stay crisp primary light (~13-14:1) and always brighter than muted #999 footnotes.
  if (wantLight && s < 0.16 && !opts.isLink && l <= 0.55) {
    const targetL = clamp(0.91 - l * 0.45, 0.62, 0.92);
    const mapped: Rgb = { ...hslToRgb(215, 0.24, targetL), a: fg.a };
    if (contrastRatio(compositeOver(mapped, bg), bg) >= targetRatio) return mapped;
  }

  if (contrastRatio(effectiveFg, bg) >= targetRatio) return fg;

  const baseHue = s < 0.12 ? (opts.isLink ? 179 : 215) : h;
  const baseSat = s < 0.12 ? (opts.isLink ? 0.56 : 0.24) : clamp(s, 0.35, 0.85);
  // Aim slightly above bare 4.5:1 when lifting low-contrast chromatic text so links/accents read cleanly.
  const searchTarget = wantLight ? Math.max(targetRatio, 5.2) : targetRatio;

  let lo = wantLight ? Math.max(l, 0.52) : 0.04;
  let hi = wantLight ? 0.96 : Math.min(l, 0.48);
  let best: Rgb = wantLight ? { ...TEXT_PRIMARY_RGB, a: fg.a } : { r: 23, g: 32, b: 51, a: fg.a };

  for (let step = 0; step < 14; step++) {
    const mid = (lo + hi) / 2;
    const candidate: Rgb = { ...hslToRgb(baseHue, baseSat, mid), a: fg.a };
    const ratio = contrastRatio(compositeOver(candidate, bg), bg);
    if (ratio >= searchTarget) {
      best = candidate;
      if (wantLight) hi = mid;
      else lo = mid;
    } else {
      if (wantLight) lo = mid;
      else hi = mid;
    }
  }

  // Final guarantee: if tinted hue or alpha fell short of AA, use crisp pure white or near-black,
  // and never return a colour with lower contrast than the original.
  if (contrastRatio(compositeOver(best, bg), bg) < targetRatio) {
    const fallback = wantLight
      ? { r: 255, g: 255, b: 255, a: Math.max(fg.a, 0.95) }
      : { r: 17, g: 24, b: 39, a: Math.max(fg.a, 0.95) };
    best = fallback;
  }
  return contrastRatio(compositeOver(best, bg), bg) >= contrastRatio(effectiveFg, bg) ? best : fg;
}

/** Parse semicolon-separated CSS declarations while preserving `!important`. */
interface CssDecl {
  prop: string;
  value: string;
  important: boolean;
}

function parseDeclarations(style: string): CssDecl[] {
  const decls: CssDecl[] = [];
  let buf = "";
  let depth = 0;
  let quote = "";
  const push = (raw: string) => {
    const idx = raw.indexOf(":");
    if (idx <= 0) return;
    const prop = raw.slice(0, idx).trim().toLowerCase();
    let value = raw.slice(idx + 1).trim();
    if (!prop || !value) return;
    let important = false;
    if (/!important$/i.test(value)) {
      important = true;
      value = value.replace(/\s*!important$/i, "").trim();
    }
    decls.push({ prop, value, important });
  };
  for (let i = 0; i < style.length; i++) {
    const ch = style[i];
    if (quote) {
      buf += ch;
      if (ch === quote && style[i - 1] !== "\\") quote = "";
      continue;
    }
    if (ch === '"' || ch === "'") {
      quote = ch;
      buf += ch;
    } else if (ch === "(") {
      depth++;
      buf += ch;
    } else if (ch === ")") {
      depth = Math.max(0, depth - 1);
      buf += ch;
    } else if (ch === ";" && depth === 0) {
      push(buf);
      buf = "";
    } else {
      buf += ch;
    }
  }
  if (buf.trim()) push(buf);
  return decls;
}

function serializeDeclarations(decls: CssDecl[]): string {
  return decls.map((d) => `${d.prop}: ${d.value}${d.important ? " !important" : ""}`).join("; ");
}

/** Rewrite colour tokens inside a CSS gradient or shorthand value using `transform`. */
function rewriteGradientOrValue(value: string, transform: (c: Rgb) => Rgb): string {
  const colourToken = /(#[0-9a-fA-F]{3,8}\b|\b(?:rgba?|hsla?)\([^)]*\))/g;
  let changed = false;
  let out = value.replace(colourToken, (m) => {
    const parsed = parseCssColor(m);
    if (!parsed) return m;
    changed = true;
    return formatRgb(transform(parsed));
  });
  // Also rewrite standalone named colours inside gradients/shorthands (e.g. "linear-gradient(white, #eee)" or "1px solid silver").
  out = out.replace(/\b([a-zA-Z]+)\b/g, (word, _g, offset: number, full: string) => {
    const lower = word.toLowerCase();
    if (!(lower in NAMED_COLOURS)) return word;
    // Skip words inside url(...) or followed by '(' (CSS function names).
    if (full[offset + word.length] === "(") return word;
    const before = full.slice(0, offset);
    const lastUrl = before.lastIndexOf("url(");
    if (lastUrl !== -1 && before.indexOf(")", lastUrl) === -1) return word;
    const parsed = parseCssColor(lower);
    if (!parsed) return word;
    changed = true;
    return formatRgb(transform(parsed));
  });
  return changed ? out : value;
}

/** Extract the primary colour from a `background` or `background-color` CSS value (for contrast tracking). */
function extractPrimaryColor(value: string): Rgb | null {
  const direct = parseCssColor(value);
  if (direct) return direct;
  // For shorthands like `#fff url(...) no-repeat` or `linear-gradient(...)`, find the first colour token.
  const fnOrHex = value.match(/(#[0-9a-fA-F]{3,8}\b|\b(?:rgba?|hsla?)\([^)]*\))/);
  if (fnOrHex) return parseCssColor(fnOrHex[1]);
  for (const token of value.split(/[\s,()]+/)) {
    const lower = token.toLowerCase();
    if (lower in NAMED_COLOURS) return parseCssColor(lower);
  }
  return null;
}

function isLikelyButton(el: Element, decls: CssDecl[]): boolean {
  const tag = el.tagName.toLowerCase();
  if (tag === "button") return true;
  if (tag === "a") {
    const hasBg = decls.some((d) => d.prop === "background" || d.prop === "background-color") || el.hasAttribute("bgcolor");
    const hasPadOrDisplay = decls.some(
      (d) =>
        d.prop === "padding" ||
        d.prop.startsWith("padding-") ||
        d.prop === "border-radius" ||
        (d.prop === "display" && (d.value.includes("block") || d.value.includes("inline-block"))),
    );
    return hasBg && hasPadOrDisplay;
  }
  if (tag === "td" || tag === "th") {
    const links = el.querySelectorAll("a");
    if (links.length === 1 && el.textContent?.trim() === links[0].textContent?.trim()) {
      return decls.some((d) => d.prop === "background" || d.prop === "background-color") || el.hasAttribute("bgcolor");
    }
  }
  return false;
}

/**
 * Heuristic for transparent PNG/SVG logos that often contain dark wordmarks on transparent backgrounds.
 * Never touches `src`, pixel data, or CSS `filter`; only applies a soft light backing plate behind
 * transparent pixels so dark logos remain visible on dark backgrounds.
 */
function isTransparentLogoCandidate(img: Element): boolean {
  const src = (img.getAttribute("src") ?? "").trim().toLowerCase();
  if (!src) return false;
  const isTransparentFormat =
    src.startsWith("data:image/svg+xml") ||
    src.startsWith("data:image/png") ||
    /\.svg(?:$|[?#])/.test(src) ||
    /\.png(?:$|[?#])/.test(src);
  if (!isTransparentFormat) return false;

  const style = (img.getAttribute("style") ?? "").toLowerCase();
  // Circular avatars (border-radius: 50% or 999px) and hidden images should never get a white box.
  if (/border-radius\s*:\s*(?:50%|99\d*px)/i.test(style)) return false;
  if (/display\s*:\s*none/i.test(style) || /opacity\s*:\s*0(?:\.0+)?(?:\s|;|$)/i.test(style)) return false;

  const wAttr = Number.parseFloat(img.getAttribute("width") ?? "");
  const hAttr = Number.parseFloat(img.getAttribute("height") ?? "");
  // Skip 1x1 tracking pixels.
  if ((wAttr > 0 && wAttr <= 2) || (hAttr > 0 && hAttr <= 2)) return false;
  // Large hero/banner PNGs are photos/illustrations, not wordmark logos.
  if (wAttr > 320 || hAttr > 160) return false;

  const alt = (img.getAttribute("alt") ?? "").toLowerCase();
  const cls = (img.getAttribute("class") ?? "").toLowerCase();
  const looksLikeLogo =
    /\blogo\b|\bbrand\b|\bwordmark\b|\bicon\b|\bsignature\b/.test(alt) ||
    /\blogo\b|\bbrand\b/.test(cls) ||
    src.startsWith("data:image/svg+xml") ||
    /\.svg(?:$|[?#])/.test(src) ||
    (wAttr > 0 && hAttr > 0 && wAttr <= 260 && hAttr <= 120);

  return looksLikeLogo;
}

/**
 * Adapt colour declarations inside a `<style>` block for dark mode:
 * - Skips leading whitespace between rules so `@media` blocks after a prior rule always parse cleanly.
 * - Unwraps `@media (prefers-color-scheme: dark)` verbatim so sender dark themes activate even on a light OS.
 * - Drops `@media (prefers-color-scheme: light)` blocks so light overrides never fight dark mode.
 */
function adaptStylesheet(css: string): string {
  let out = "";
  let i = 0;
  while (i < css.length) {
    while (i < css.length && /\s/.test(css[i])) {
      out += css[i];
      i++;
    }
    if (i >= css.length) break;

    if (css[i] === "@") {
      const brace = css.indexOf("{", i);
      if (brace === -1) {
        out += css.slice(i);
        break;
      }
      const prelude = css.slice(i, brace);
      let depth = 1;
      let j = brace + 1;
      while (j < css.length && depth > 0) {
        if (css[j] === "{") depth++;
        else if (css[j] === "}") depth--;
        j++;
      }
      const blockBody = css.slice(brace + 1, j - 1);
      if (DARK_MEDIA_RE.test(prelude)) {
        // Activate sender's own dark rules unconditionally (independent of OS prefers-color-scheme).
        out += blockBody;
      } else if (LIGHT_MEDIA_RE.test(prelude)) {
        // Drop light-only overrides while rendering in dark mode.
      } else {
        out += `${prelude}{${adaptStylesheet(blockBody)}}`;
      }
      i = j;
      continue;
    }

    const brace = css.indexOf("{", i);
    if (brace === -1) {
      out += css.slice(i);
      break;
    }
    const end = css.indexOf("}", brace + 1);
    if (end === -1) {
      out += css.slice(i);
      break;
    }
    const selector = css.slice(i, brace);
    const body = css.slice(brace + 1, end);
    const decls = parseDeclarations(body);
    const isLinkRule = /(?:^|[\s,>])a(?:\.|#|[\s,>]|$)/i.test(selector);
    const isBtnRule = /\b(?:btn|button|cta)\b/i.test(selector);

    let ruleBg: Rgb = CANVAS_RGB;
    for (const d of decls) {
      if (d.prop === "background-color" || d.prop === "background") {
        const parsed = extractPrimaryColor(d.value);
        if (parsed && parsed.a > 0) {
          const adapted = adaptBackgroundColor(parsed, { isButton: isBtnRule });
          ruleBg = compositeOver(adapted, CANVAS_RGB);
        }
        d.value = rewriteGradientOrValue(d.value, (c) => adaptBackgroundColor(c, { isButton: isBtnRule }));
      }
    }
    for (const d of decls) {
      if (d.prop === "color") {
        const parsed = parseCssColor(d.value);
        if (parsed) d.value = formatRgb(adaptTextColor(parsed, ruleBg, { isLink: isLinkRule }));
      } else if (d.prop === "border-color" || d.prop.endsWith("-border-color") || /^border(?:-(?:top|right|bottom|left))?-color$/.test(d.prop)) {
        d.value = rewriteGradientOrValue(d.value, adaptBorderColor);
      } else if (/^border(?:-(?:top|right|bottom|left))?$/.test(d.prop)) {
        d.value = rewriteGradientOrValue(d.value, adaptBorderColor);
      }
    }

    const ruleHasColor = decls.some((d) => d.prop === "color");
    if (!ruleHasColor && relativeLuminance(ruleBg) > 0.45) {
      decls.push({ prop: "color", value: "#172033", important: false });
    }
    out += `${selector}{ ${serializeDeclarations(decls)} }`;
    i = end + 1;
  }
  return out;
}

/**
 * Walk a parsed document body top-down, tracking each element's effective background so every
 * inline style / legacy HTML colour attribute adapts with guaranteed WCAG AA readability.
 */
function adaptElementTree(el: Element, parentBg: Rgb, depth: number): void {
  const tag = el.tagName.toLowerCase();

  if (tag === "style") {
    el.textContent = adaptStylesheet(el.textContent ?? "");
    return;
  }

  // Images are never filtered or pixel-altered; only transparent logo candidates get a soft light backing plate.
  if (tag === "img") {
    if (isTransparentLogoCandidate(el) && relativeLuminance(parentBg) < 0.25) {
      const decls = parseDeclarations(el.getAttribute("style") ?? "");
      if (!decls.some((d) => d.prop === "background" || d.prop === "background-color")) {
        decls.push({ prop: "background-color", value: DARK_MAIL_PALETTE.logoPlate, important: false });
        if (!decls.some((d) => d.prop === "border-radius")) {
          decls.push({ prop: "border-radius", value: "4px", important: false });
        }
        el.setAttribute("style", serializeDeclarations(decls));
      }
    }
    return;
  }

  const decls = parseDeclarations(el.getAttribute("style") ?? "");
  const button = isLikelyButton(el, decls);
  const isLink = tag === "a";
  let effectiveBg = parentBg;
  let styleChanged = false;

  // 1. Legacy `bgcolor` attribute (tables, cells, body)
  const bgcolorAttr = el.getAttribute("bgcolor");
  if (bgcolorAttr) {
    const parsed = parseCssColor(bgcolorAttr);
    if (parsed) {
      const adapted = adaptBackgroundColor(parsed, { isButton: button, parentBg, depth });
      el.setAttribute("bgcolor", formatRgb(adapted));
      effectiveBg = compositeOver(adapted, parentBg);
    }
  }

  // 2. Inline `background` / `background-color`
  for (const d of decls) {
    if (d.prop === "background-color" || d.prop === "background") {
      const next = rewriteGradientOrValue(d.value, (c) => adaptBackgroundColor(c, { isButton: button, parentBg, depth }));
      if (next !== d.value) {
        d.value = next;
        styleChanged = true;
      }
      const primary = extractPrimaryColor(d.value);
      if (primary && primary.a > 0) {
        effectiveBg = compositeOver(primary, parentBg);
      }
    }
  }

  // 3. Inline `color` and border colours (evaluated against the element's real effective background)
  let hasExplicitColor = false;
  for (const d of decls) {
    if (d.prop === "color") {
      hasExplicitColor = true;
      const parsed = parseCssColor(d.value);
      if (parsed) {
        const adapted = adaptTextColor(parsed, effectiveBg, { isLink });
        const next = formatRgb(adapted);
        if (next !== d.value) {
          d.value = next;
          styleChanged = true;
        }
      }
    } else if (/^border(?:-(?:top|right|bottom|left))?(?:-color)?$/.test(d.prop)) {
      const next = rewriteGradientOrValue(d.value, adaptBorderColor);
      if (next !== d.value) {
        d.value = next;
        styleChanged = true;
      }
    }
  }

  // 4. Legacy `<font color="...">` or `<body text="...">`
  const colorAttr = el.getAttribute("color");
  if (colorAttr) {
    hasExplicitColor = true;
    const parsed = parseCssColor(colorAttr);
    if (parsed) {
      const adapted = adaptTextColor(parsed, effectiveBg, { isLink });
      el.setAttribute("color", formatRgb(adapted));
    }
  }
  const borderColorAttr = el.getAttribute("bordercolor");
  if (borderColorAttr) {
    const parsed = parseCssColor(borderColorAttr);
    if (parsed) el.setAttribute("bordercolor", formatRgb(adaptBorderColor(parsed)));
  }

  // 5. If an uncoloured link sits on a preserved bright or saturated background (e.g. yellow header
  // or coloured CTA button), ensure its colour meets WCAG AA instead of inheriting low-contrast teal.
  if (isLink && !hasExplicitColor && effectiveBg !== CANVAS_RGB && contrastRatio(DARK_LINK_RGB, effectiveBg) < 4.5) {
    decls.push({ prop: "color", value: formatRgb(adaptTextColor(DARK_LINK_RGB, effectiveBg, { isLink: true })), important: false });
    styleChanged = true;
  } else if (!hasExplicitColor && relativeLuminance(effectiveBg) > 0.45 && relativeLuminance(parentBg) <= 0.35) {
    // If a brand banner/button stayed bright (e.g. yellow header) and has no explicit inline text
    // colour, ensure default light dark-mode text does not become light-on-light.
    decls.push({ prop: "color", value: "#172033", important: false });
    styleChanged = true;
  }

  if (styleChanged) {
    el.setAttribute("style", serializeDeclarations(decls));
  }

  const nextDepth = effectiveBg !== parentBg ? depth + 1 : depth;
  for (const child of Array.from(el.children)) {
    adaptElementTree(child, effectiveBg, nextDepth);
  }
}

/** Strip `@media (prefers-color-scheme: dark)` blocks for light/original rendering so a dark OS never fires them on a light sheet. */
function stripDarkMediaFromStylesheet(css: string): string {
  let out = "";
  let i = 0;
  while (i < css.length) {
    while (i < css.length && /\s/.test(css[i])) {
      out += css[i];
      i++;
    }
    if (i >= css.length) break;

    if (css[i] === "@") {
      const brace = css.indexOf("{", i);
      if (brace === -1) {
        out += css.slice(i);
        break;
      }
      const prelude = css.slice(i, brace);
      let depth = 1;
      let j = brace + 1;
      while (j < css.length && depth > 0) {
        if (css[j] === "{") depth++;
        else if (css[j] === "}") depth--;
        j++;
      }
      if (!DARK_MEDIA_RE.test(prelude)) {
        out += css.slice(i, j);
      }
      i = j;
      continue;
    }

    const end = css.indexOf("}", i);
    if (end === -1) {
      out += css.slice(i);
      break;
    }
    out += css.slice(i, end + 1);
    i = end + 1;
  }
  return out;
}

/**
 * Prepare email HTML for light themes or "Show original colours":
 * - Returns `html` byte-identical for every email without a `<style>` `@media (prefers-color-scheme: dark)` block.
 * - Neutralizes dark-mode `@media` blocks only when present so a dark OS cannot turn light/original sheets dark.
 */
export function adaptLightMailHtml(html: string): string {
  if (!html.trim() || !hasNativeDarkMode(html)) return html;
  if (typeof DOMParser === "undefined") return html;
  const doc = new DOMParser().parseFromString(`<!doctype html><html><head></head><body>${html}</body></html>`, "text/html");
  for (const styleEl of [...Array.from(doc.head.querySelectorAll("style")), ...Array.from(doc.body.querySelectorAll("style"))]) {
    styleEl.textContent = stripDarkMediaFromStylesheet(styleEl.textContent ?? "");
  }
  const headStyles = Array.from(doc.head.querySelectorAll("style"))
    .map((s) => s.outerHTML)
    .join("");
  return `${headStyles}${doc.body.innerHTML}`;
}

/**
 * Adapt already-sanitized email HTML for display inside Mindy's dark reader frame.
 *
 * - Messages with `<style>` `@media (prefers-color-scheme: dark)` rules have their dark rules
 *   unwrapped unconditionally (and light-mode rules dropped) while adapting fallback light rules,
 *   so sender dark themes activate reliably even when the OS is in light mode.
 * - All other messages have their light surfaces, dark text, inline colours, legacy HTML attributes,
 *   and embedded `<style>` blocks adapted cleanly while keeping images untouched.
 */
export function adaptDarkMailHtml(html: string): string {
  if (!html.trim()) return html;
  if (typeof DOMParser === "undefined") return html;

  const doc = new DOMParser().parseFromString(`<!doctype html><html><head></head><body>${html}</body></html>`, "text/html");
  const nativeDark = [...Array.from(doc.head.querySelectorAll("style")), ...Array.from(doc.body.querySelectorAll("style"))]
    .some((el) => DARK_MEDIA_RE.test(el.textContent ?? ""));

  for (const styleEl of Array.from(doc.head.querySelectorAll("style"))) {
    styleEl.textContent = adaptStylesheet(styleEl.textContent ?? "");
  }
  if (nativeDark) {
    // Only adapt `<style>` elements (unwrapping sender's dark rules); preserve sender's own DOM markup.
    for (const styleEl of Array.from(doc.body.querySelectorAll("style"))) {
      styleEl.textContent = adaptStylesheet(styleEl.textContent ?? "");
    }
  } else {
    for (const child of Array.from(doc.body.children)) {
      adaptElementTree(child, CANVAS_RGB, 0);
    }
  }
  const headStyles = Array.from(doc.head.querySelectorAll("style"))
    .map((s) => s.outerHTML)
    .join("");
  return `${headStyles}${doc.body.innerHTML}`;
}
