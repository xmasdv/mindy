/**
 * 14-case sanitized email corpus for dark-mode reader regression testing (#137).
 * Cases 6 and 7 load the real repository fixtures from `src-tauri/tests/fixtures/`.
 */
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

export interface MailFixture {
  id: number;
  name: string;
  html: string;
  /** True when the message ships its own `@media (prefers-color-scheme: dark)` stylesheet. */
  nativeDark?: boolean;
}

const readRepoFixture = (name: string) =>
  readFileSync(resolve(process.cwd(), "src-tauri/tests/fixtures", name), "utf8");

// Tiny valid 1x1 / 16x16 SVG & PNG data URIs (already-sanitized inline image representations).
const DARK_SVG_LOGO =
  "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSIxMjAiIGhlaWdodD0iMzIiPjx0ZXh0IHk9IjI0IiBmaWxsPSIjMTExIj5BQ01FPC90ZXh0Pjwvc3ZnPg==";
const TRANSPARENT_PNG_LOGO =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAQAAAAECAYAAACp8Z5+AAAAEElEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
const PHOTO_JPEG =
  "data:image/jpeg;base64,/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAgGBgcGBQgHBwcJCQgKDBQNDAsLDBkSEw8UHRofHh0aHBwgJC4nICIsIxwcKDcpLDAxNDQ0Hyc5PTgyPC4zNDL/wAALCAABAAEBAREA/8QAFAABAAAAAAAAAAAAAAAAAAAACf/EABQQAQAAAAAAAAAAAAAAAAAAAAD/2gAIAQEAAD8AVN//2Q==";

export function buildMailCorpus(): MailFixture[] {
  return [
    {
      id: 1,
      name: "plain-text-only",
      html: `<div style="white-space: pre-wrap">Hi team,\n\nPlease review the quarterly report before Friday.\n\nThanks,\nAna</div>`,
    },
    {
      id: 2,
      name: "simple-html-no-colours",
      html: `<p>Hello <b>Chris</b>, please check <a href="https://example.com/docs">the updated guide</a>.</p><blockquote><p>Previous note from yesterday.</p></blockquote>`,
    },
    {
      id: 3,
      name: "native-prefers-color-scheme-dark",
      nativeDark: true,
      html: `<style>.box { background-color: #ffffff; color: #111111 } @media (prefers-color-scheme: dark) { .box { background-color: #161b22; color: #f0f6fc } a { color: #58a6ff } }</style><div class="box"><p>Native dark mode supported.</p><a href="https://example.com">Read more</a></div>`,
    },
    {
      id: 4,
      name: "inline-colours-newsletter-white-cards-on-grey",
      html: `<table width="100%" bgcolor="#f3f4f6" style="background-color: #f3f4f6; padding: 20px"><tr><td><table width="600" bgcolor="#ffffff" style="background-color: #ffffff; border: 1px solid #e5e7eb"><tr><td style="padding: 16px; color: #111827"><h2 style="color: #000000">Weekly Digest</h2><p style="color: #374151">Updates from the engineering team.</p><font color="#1d4ed8">Highlighted notice</font><p><a href="https://example.com/cta" style="display: inline-block; padding: 10px 18px; background-color: #2563eb; color: #ffffff; border-radius: 6px">Open dashboard</a></p></td></tr></table></td></tr></table>`,
    },
    {
      id: 5,
      name: "linkedin-digest-hidden-preheader-avatars-buttons",
      html: `<div style="max-height: 0; max-width: 0; overflow: hidden; opacity: 0; visibility: hidden">You have 3 new profile views this week</div><table width="100%" style="background-color: #f4f2ee"><tr><td style="background-color: #ffffff; padding: 16px; color: #191919"><img src="${TRANSPARENT_PNG_LOGO}" alt="Alex avatar" width="48" height="48" style="border-radius: 50%"><p style="color: #000000">Alex invited you to connect.</p><a href="https://linkedin.example/in/alex" style="display: inline-block; padding: 8px 16px; background-color: #0a66c2; color: #ffffff; border-radius: 20px">Accept</a></td></tr></table>`,
    },
    {
      id: 6,
      name: "github-notifications-fixture",
      html: readRepoFixture("github_actions.html"),
    },
    {
      id: 7,
      name: "existing-newsletter-fixture",
      html: readRepoFixture("newsletter.html"),
    },
    {
      id: 8,
      name: "marketplace-bank-yellow-header-price-table-cta",
      html: `<table width="100%" bgcolor="#ededed"><tr><td bgcolor="#ffe600" style="background-color: #ffe600; padding: 16px; color: #333333"><strong>Mercado Pago</strong> · <a href="https://mp.example/help">Help</a></td></tr><tr><td bgcolor="#ffffff" style="background-color: #ffffff; padding: 20px; color: #222222"><table width="100%" style="border: 1px solid #dddddd"><tr><td style="color: #555555; border-bottom: 1px solid #eeeeee">Subtotal</td><td style="color: #111111; border-bottom: 1px solid #eeeeee">$14.900</td></tr></table><p><a href="https://mp.example/receipt" style="display: inline-block; padding: 12px 24px; background-color: #3483fa; color: #ffffff; border-radius: 6px">View receipt</a></p></td></tr></table>`,
    },
    {
      id: 9,
      name: "transparent-png-svg-logos-with-dark-text",
      html: `<div style="background-color: #ffffff; padding: 16px"><img src="${DARK_SVG_LOGO}" alt="Acme Logo" width="120" height="32"><img src="${TRANSPARENT_PNG_LOGO}" alt="Partner Brand Logo" width="96" height="28"><img src="${PHOTO_JPEG}" alt="Product photo" width="400" height="240"><p style="color: #222222">Welcome aboard.</p></div>`,
    },
    {
      id: 10,
      name: "background-images-and-gradients-in-table-cells",
      html: `<table width="100%"><tr><td style="background: linear-gradient(180deg, #ffffff 0%, #e5e7eb 100%); color: #111111; padding: 20px">Gradient hero card</td></tr><tr><td style="background: #f8fafc url(https://cdn.example/pattern.png) no-repeat; color: #1f2937; padding: 16px">Cell with background image</td></tr></table>`,
    },
    {
      id: 11,
      name: "low-contrast-greys-blue-links-and-already-dark-section",
      html: `<div style="background-color: #ffffff; padding: 16px"><p style="color: #999999">Unsubscribe footnote in low-contrast grey.</p><p><a href="https://example.com" style="color: #0000ee">Classic blue link</a></p></div><div style="background-color: #1a202c; padding: 16px"><p style="color: #e2e8f0">Already dark footer with light text.</p><a href="https://example.com/status" style="color: #90cdf4">System status</a></div>`,
    },
    {
      id: 12,
      name: "signature-with-images-and-quoted-replies",
      html: `<p style="color: #111111">Sounds good, let's ship it.</p><div style="border-top: 1px solid #d1d5db; padding-top: 8px"><img src="${DARK_SVG_LOGO}" alt="Company signature logo" width="100" height="24"><p style="color: #4b5563">Sofia · Product Lead</p></div><blockquote style="border-left: 3px solid #cccccc; color: #555555; padding-left: 12px"><p>On Fri, Dan wrote:</p><p style="color: #333333">Are we ready for 1.1?</p></blockquote>`,
    },
    {
      id: 13,
      name: "forwarded-rfc822-and-outlook-msonormal",
      html: `<style>p.MsoNormal, div.MsoNormal { color: #000000; background-color: #ffffff } span.EmailStyle18 { color: #1f497d }</style><div class="WordSection1"><p class="MsoNormal">FYI — see forwarded message below.</p><div style="border-top: 1px solid #e1e1e1; padding-top: 8px"><p class="MsoNormal"><b>From:</b> ops@example.com<br><b>Subject:</b> Fwd: Maintenance window</p><p class="MsoNormal"><span class="EmailStyle18">Scheduled for Sunday 02:00 UTC.</span></p></div></div>`,
    },
    {
      id: 14,
      name: "very-long-fixed-table-widths",
      html: `<table width="1280" style="width: 1280px; background-color: #ffffff; border: 1px solid #d0d7de"><tr><td width="400" style="width: 400px; color: #111111">Column A with fixed width</td><td width="440" style="width: 440px; color: #333333">Column B with fixed width</td><td width="440" style="width: 440px; color: #24292f"><a href="https://example.com/report" style="color: #0969da">Full wide report link</a></td></tr></table>`,
    },
  ];
}
