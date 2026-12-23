import { chromium } from "/work/node_modules/@playwright/test/index.mjs";
import fs from "node:fs";
import path from "node:path";

const OUT_DIR = "/out/hd_frames";
fs.mkdirSync(OUT_DIR, { recursive: true });

const BASE_URL = "http://127.0.0.1:5207";
// Exact 16:9 @ 2x -> 2560x1440 lossless Retina PNG frames
const VIEWPORT = { width: 1280, height: 720 };
const DEVICE_SCALE = 2;
const FPS = 30;
const FRAME_MS = 1000 / FPS;

// ---------------------------------------------------------------------------
// Cursor overlay + smooth eased movement & click/typing instrumentation
// ---------------------------------------------------------------------------

const CURSOR_CSS_AND_DOM = `
  (() => {
    if (document.getElementById("mindy-demo-cursor-root")) return;
    const style = document.createElement("style");
    style.id = "mindy-demo-cursor-style";
    style.textContent = \`
      #mindy-demo-cursor-root {
        position: fixed;
        inset: 0;
        pointer-events: none;
        z-index: 2147483647;
        overflow: hidden;
      }
      #mindy-demo-cursor {
        position: fixed;
        top: 0;
        left: 0;
        width: 26px;
        height: 26px;
        transform: translate3d(640px, 360px, 0);
        will-change: transform;
        filter: drop-shadow(0 2px 5px rgba(17, 24, 32, 0.38));
      }
      .mindy-cursor-ripple {
        position: fixed;
        top: 0;
        left: 0;
        width: 34px;
        height: 34px;
        margin-left: -17px;
        margin-top: -17px;
        border-radius: 9999px;
        border: 2.5px solid #0A7F7D;
        background: rgba(10, 127, 125, 0.18);
        pointer-events: none;
        transform: translate3d(var(--rx), var(--ry), 0) scale(0.2);
        opacity: 0;
        animation: mindy-ripple-pop 360ms cubic-bezier(0.22, 1, 0.36, 1) forwards;
      }
      @keyframes mindy-ripple-pop {
        0% { transform: translate3d(var(--rx), var(--ry), 0) scale(0.25); opacity: 0.88; }
        100% { transform: translate3d(var(--rx), var(--ry), 0) scale(1.15); opacity: 0; }
      }
    \`;
    document.head.appendChild(style);

    const root = document.createElement("div");
    root.id = "mindy-demo-cursor-root";
    root.innerHTML = \`
      <div id="mindy-demo-cursor">
        <svg viewBox="0 0 28 28" width="26" height="26" fill="none" xmlns="http://www.w3.org/2000/svg">
          <path d="M5 3.5L22.5 14.5L14.2 16.4L10.4 24L5 3.5Z"
                fill="#111820" stroke="#FFFFFF" stroke-width="2" stroke-linejoin="round"/>
        </svg>
      </div>
    \`;
    document.documentElement.appendChild(root);
  })();
`;

async function ensureCursor(page, x = 640, y = 360) {
  await page.evaluate(
    ({ script, ix, iy }) => {
      eval(script);
      const cur = document.getElementById("mindy-demo-cursor");
      if (cur) cur.style.transform = `translate3d(${ix}px, ${iy}px, 0)`;
    },
    { script: CURSOR_CSS_AND_DOM, ix: x, iy: y }
  );
  await page.mouse.move(x, y);
  return { x, y };
}

function easeInOutCubic(u) {
  return u < 0.5 ? 4 * u * u * u : 1 - Math.pow(-2 * u + 2, 3) / 2;
}

class LosslessDemoSession {
  constructor(page, cdp, clipId, initialPos = { x: 640, y: 360 }) {
    this.page = page;
    this.cdp = cdp;
    this.clipId = clipId;
    this.dir = path.join(OUT_DIR, clipId);
    fs.rmSync(this.dir, { recursive: true, force: true });
    fs.mkdirSync(this.dir, { recursive: true });
    this.pos = { ...initialPos };
    this.frameIdx = 0;
    this.events = [];
  }

  now() {
    return Number((this.frameIdx / FPS).toFixed(3));
  }

  framePath(idx) {
    return path.join(this.dir, `frame_${String(idx).padStart(5, "0")}.png`);
  }

  async captureFrame() {
    const out = this.framePath(this.frameIdx);
    await this.page.screenshot({ path: out, type: "png" });
    this.frameIdx += 1;
    return out;
  }

  /** Capture 1 lossless PNG and hardlink for remaining static hold frames. */
  async hold(ms) {
    const count = Math.max(1, Math.round(ms / FRAME_MS));
    const first = await this.captureFrame();
    for (let i = 1; i < count; i++) {
      fs.linkSync(first, this.framePath(this.frameIdx));
      this.frameIdx += 1;
    }
  }

  /** Advance real UI animations/transitions while capturing every frame. */
  async animate(ms) {
    const count = Math.max(1, Math.round(ms / FRAME_MS));
    for (let i = 0; i < count; i++) {
      await this.page.waitForTimeout(FRAME_MS);
      await this.captureFrame();
    }
  }

  async setCursorDom(x, y) {
    await this.page.evaluate(
      ({ cx, cy }) => {
        const cur = document.getElementById("mindy-demo-cursor");
        if (cur) cur.style.transform = `translate3d(${cx}px, ${cy}px, 0)`;
      },
      { cx: x, cy: y }
    );
  }

  async triggerRipple(x, y) {
    await this.page.evaluate(
      ({ rx, ry }) => {
        const root = document.getElementById("mindy-demo-cursor-root");
        if (!root) return;
        const r = document.createElement("div");
        r.className = "mindy-cursor-ripple";
        r.style.setProperty("--rx", `${rx}px`);
        r.style.setProperty("--ry", `${ry}px`);
        root.appendChild(r);
        setTimeout(() => r.remove(), 420);
      },
      { rx: x, ry: y }
    );
  }

  async moveTo(targetX, targetY, ms = 420) {
    const startX = this.pos.x;
    const startY = this.pos.y;
    const steps = Math.max(4, Math.round(ms / FRAME_MS));
    for (let i = 1; i <= steps; i++) {
      const u = easeInOutCubic(i / steps);
      const cx = startX + (targetX - startX) * u;
      const cy = startY + (targetY - startY) * u;
      await this.page.mouse.move(cx, cy);
      await this.setCursorDom(cx, cy);
      await this.page.waitForTimeout(12);
      await this.captureFrame();
    }
    this.pos = { x: targetX, y: targetY };
  }

  async moveToEl(locator, { moveMs = 420, offsetX = 0.5, offsetY = 0.5 } = {}) {
    await locator.waitFor({ state: "visible", timeout: 10000 });
    const box = await locator.boundingBox();
    if (!box) throw new Error(`No boundingBox for locator`);
    const tx = box.x + box.width * offsetX;
    const ty = box.y + box.height * offsetY;
    await this.moveTo(tx, ty, moveMs);
    return { x: tx, y: ty, box };
  }

  async clickEl(
    locator,
    { label, moveMs = 400, offsetX = 0.5, offsetY = 0.5, button = "left", modifiers = [], pauseBefore = 60, pauseAfter = 240 } = {}
  ) {
    const { x, y, box } = await this.moveToEl(locator, { moveMs, offsetX, offsetY });
    if (pauseBefore > 0) await this.hold(pauseBefore);
    for (const m of modifiers) await this.page.keyboard.down(m);
    await this.triggerRipple(x, y);
    const t = this.now();
    await this.page.mouse.click(x, y, { button });
    for (const m of [...modifiers].reverse()) await this.page.keyboard.up(m);
    this.events.push({ type: "click", label, t, x: Math.round(x), y: Math.round(y), button });
    if (pauseAfter > 0) {
      const animMs = Math.min(pauseAfter, 360);
      await this.animate(animMs);
      if (pauseAfter > animMs) {
        await this.hold(pauseAfter - animMs);
      }
    }
    return { x, y, box, t };
  }

  async typeText(text, { label, charMs = 45 } = {}) {
    const tStart = this.now();
    const keyTimes = [];
    for (let i = 0; i < text.length; i++) {
      const ch = text[i];
      const t = this.now();
      keyTimes.push(t);
      if (ch === "\n") {
        await this.page.keyboard.press("Enter");
      } else {
        await this.page.keyboard.type(ch, { delay: 0 });
      }
      await this.page.waitForTimeout(Math.max(16, charMs));
      await this.captureFrame();
    }
    const tEnd = this.now();
    this.events.push({ type: "type", label, text, tStart, tEnd, keyTimes });
    return { tStart, tEnd };
  }
}

// ---------------------------------------------------------------------------
// App boot with Tauri IPC mock shim
// ---------------------------------------------------------------------------

async function boot(page, { theme = "light", colorScheme = "light", locale = "en", trackers = 3, seedContacts = true } = {}) {
  page.on("pageerror", (err) => console.error("PAGEERROR:", err.message));
  await page.emulateMedia({ colorScheme, reducedMotion: "no-preference" });
  await page.addInitScript(
    ({ selectedTheme, selectedLocale, trackersCount, wantContacts }) => {
      localStorage.clear();
      localStorage.setItem("mindy.ui.theme", selectedTheme);
      localStorage.setItem("mindy.ui.locale", selectedLocale);

      let mockPromise = null;
      let seeding = null;
      function getMock() {
        if (!mockPromise) {
          mockPromise = import("/src/lib/mock.ts");
          seeding = mockPromise.then(async ({ mockInvoke }) => {
            if (wantContacts) {
              const people = [
                {
                  name: "Grace Hopper",
                  emails: [
                    { label: "work", value: "grace@navy.example" },
                    { label: "personal", value: "grace.hopper@home.example" },
                  ],
                  phones: [{ label: "mobile", value: "+1 555 014 8821" }],
                  org: "Compiler Lab",
                  title: "Lead Architect",
                  notes: "Prefers Thursday afternoons for reviews.",
                  favorite: true,
                },
                {
                  name: "Alan Turing",
                  emails: [
                    { label: "work", value: "alan@bletchley.example" },
                    { label: "personal", value: "alan.turing@home.example" },
                  ],
                  phones: [{ label: "mobile", value: "+44 20 7946 0199" }],
                  org: "Research Group",
                  title: "Principal Researcher",
                  notes: "Quarterly planning collaborator.",
                  favorite: true,
                },
                {
                  name: "Katherine Johnson",
                  emails: [{ label: "work", value: "katherine@nasa.example" }],
                  phones: [{ label: "work", value: "+1 757 555 0142" }],
                  org: "Flight Dynamics",
                  title: "Lead Mathematician",
                  notes: "Orbital trajectory review.",
                  favorite: true,
                },
              ];
              const ids = [];
              for (const p of people) {
                const contact = {
                  id: "",
                  uid: "",
                  displayName: p.name,
                  given: null,
                  family: null,
                  emails: p.emails,
                  phones: p.phones,
                  org: p.org,
                  title: p.title,
                  notes: p.notes,
                  addresses: [],
                  websites: [],
                  handles: [],
                  related: [],
                  hasPhoto: false,
                  groups: [],
                  source: { kind: "local" },
                  etag: null,
                  readOnly: false,
                  favorite: p.favorite,
                  updated: new Date().toISOString(),
                };
                const saved = await mockInvoke("save_contact", { contact, photo: null });
                if (saved && saved.id) ids.push(saved.id);
              }
              if (ids.length >= 2) {
                await mockInvoke("save_group", { group: { id: "", name: "Engineering", members: ids } });
              }
            }
          });
        }
        return { mockPromise, seeding };
      }

      let callbackId = 1;
      const internals = {
        metadata: {
          currentWindow: { label: "main" },
          currentWebview: { windowLabel: "main", label: "main" },
        },
        transformCallback: () => callbackId++,
        unregisterCallback: () => {},
        convertFileSrc: (p) => p,
        invoke: async (cmd, args = {}) => {
          switch (cmd) {
            case "plugin:window|is_maximized":
              return false;
            case "plugin:window|minimize":
            case "plugin:window|toggle_maximize":
            case "plugin:window|close":
            case "plugin:window|start_dragging":
              return null;
            case "plugin:event|listen":
              return callbackId++;
            case "plugin:event|unlisten":
              return null;
            case "plugin:app|version":
              return "1.6.0";
            case "updater_configured":
              return false;
            case "read_language":
              return selectedLocale;
            default: {
              const { mockPromise: mp, seeding: sd } = getMock();
              await sd;
              const { mockInvoke } = await mp;
              const res = await mockInvoke(cmd, args);
              if (cmd === "get_message" && res && typeof res === "object") {
                if (trackersCount > 0) {
                  res.trackersBlocked = trackersCount;
                  res.remoteImages = "blocked";
                  res.senderVerified = true;
                  res.senderState = { kind: "verified" };
                }
              }
              return res;
            }
          }
        },
      };

      Object.defineProperty(window, "__TAURI_INTERNALS__", { value: internals, configurable: true });
      Object.defineProperty(window, "__TAURI_EVENT_PLUGIN_INTERNALS__", {
        value: { unregisterListener: () => {} },
        configurable: true,
      });
    },
    {
      selectedTheme: theme,
      selectedLocale: locale,
      trackersCount: trackers,
      wantContacts: seedContacts,
    }
  );

  await page.goto(BASE_URL + "/");
  await page.locator('[role="row"]').first().waitFor({ state: "visible", timeout: 15000 });
  await page.waitForTimeout(350);
  await page.evaluate(() => document.fonts.ready);
}

async function openClipSession(browser, clipName, bootOpts, initialCursor = { x: 640, y: 360 }) {
  const ctx = await browser.newContext({
    viewport: VIEWPORT,
    deviceScaleFactor: DEVICE_SCALE,
  });
  const page = await ctx.newPage();
  const cdp = await ctx.newCDPSession(page);
  await boot(page, bootOpts);
  await ensureCursor(page, initialCursor.x, initialCursor.y);
  const demo = new LosslessDemoSession(page, cdp, clipName, initialCursor);
  return { ctx, page, cdp, demo };
}

async function closeClipSession({ ctx, demo }, clipName, eventsMap) {
  const totalS = demo.now();
  await ctx.close();
  eventsMap[clipName] = {
    dir: clipName,
    frames: demo.frameIdx,
    duration_s: totalS,
    events: demo.events,
  };
  console.log(`Captured ${clipName}: ${demo.frameIdx} lossless 2560x1440 PNGs (${totalS.toFixed(2)}s, ${demo.events.length} events)`);
}

// ---------------------------------------------------------------------------
// 6 Live Interactive Clips + 4 Full-Bleed Theme Plates (all 2560x1440 PNG)
// ---------------------------------------------------------------------------

async function run() {
  const browser = await chromium.launch({ headless: true });
  const eventsMap = {};
  const boxes = {};

  // CLIP 1: Unified inbox -> All inboxes click -> hover rows -> open message -> Flagged
  {
    const rec = await openClipSession(browser, "clip1_unified", { trackers: 3 }, { x: 460, y: 280 });
    const { page, demo } = rec;
    const inboxNav = page.getByRole("treeitem", { name: /^Inbox$/i }).or(page.getByRole("button", { name: /^Inbox$/i })).first();
    if (await inboxNav.count()) {
      await inboxNav.click();
      await page.waitForTimeout(250);
    }
    await ensureCursor(page, 440, 260);
    await demo.hold(240);

    const allNav = page.getByRole("button", { name: /All inboxes/i }).or(page.getByRole("treeitem", { name: /All inboxes/i })).first();
    await demo.clickEl(allNav, { label: "all_inboxes", moveMs: 420, pauseAfter: 480 });

    const rows = page.locator('[role="row"]');
    await demo.moveToEl(rows.nth(0), { moveMs: 320, offsetX: 0.45, offsetY: 0.5 });
    await demo.hold(220);
    await demo.moveToEl(rows.nth(1), { moveMs: 280, offsetX: 0.45, offsetY: 0.5 });
    await demo.hold(220);
    await demo.clickEl(rows.nth(0), { label: "open_msg_1", moveMs: 280, offsetX: 0.35, offsetY: 0.5, pauseAfter: 700 });

    const flaggedNav = page.getByRole("button", { name: /Flagged/i }).or(page.getByRole("treeitem", { name: /Flagged/i })).first();
    await demo.clickEl(flaggedNav, { label: "flagged_filter", moveMs: 450, pauseAfter: 1000 });

    await closeClipSession(rec, "clip1_unified", eventsMap);
  }

  // CLIP 2: Multi-select -> Right-click -> Move to… -> show both accounts -> move to grace@example.test -> Undo
  {
    const rec = await openClipSession(browser, "clip2_cross_move", { trackers: 3 }, { x: 420, y: 150 });
    const { page, demo } = rec;
    const allNav = page.getByRole("button", { name: /All inboxes/i }).or(page.getByRole("treeitem", { name: /All inboxes/i })).first();
    if (await allNav.count()) {
      await allNav.click();
      await page.waitForTimeout(250);
    }
    await ensureCursor(page, 420, 150);
    await demo.hold(200);

    const rows = page.locator('[role="row"]');
    await demo.clickEl(rows.nth(0), { label: "select_row_0", moveMs: 300, offsetX: 0.35, pauseAfter: 200 });
    await demo.clickEl(rows.nth(1), { label: "ctrl_select_1", moveMs: 240, offsetX: 0.35, modifiers: ["Control"], pauseAfter: 200 });
    await demo.clickEl(rows.nth(2), { label: "ctrl_select_2", moveMs: 240, offsetX: 0.35, modifiers: ["Control"], pauseAfter: 260 });

    await demo.clickEl(rows.nth(0), { label: "context_menu", moveMs: 280, offsetX: 0.52, button: "right", pauseAfter: 360 });

    const moveToItem = page.locator('[role="menuitem"]').filter({ hasText: /Move to/i }).first();
    await demo.moveToEl(moveToItem, { moveMs: 380 });
    await moveToItem.focus();
    await page.keyboard.press("ArrowRight");
    await demo.animate(240);

    const submenu = page.locator('.menu.sub[role="menu"]').first();
    await submenu.waitFor({ state: "visible", timeout: 5000 });

    // Move horizontally into the submenu at Move to…'s y-level so we never trigger pointerenter on sibling items below
    const subBox = await submenu.boundingBox();
    if (subBox) {
      await demo.moveTo(subBox.x + 28, demo.pos.y, 160);
    }

    // Scroll submenu cleanly inside itself so grace@example.test and its Archive folder are centered in view
    await submenu.evaluate((el) => {
      const items = [...el.querySelectorAll('[role="menuitem"]')].filter((n) => /Archive/i.test(n.textContent || ""));
      const target = items[items.length - 1];
      if (target) {
        el.scrollTop = Math.max(0, target.offsetTop - el.clientHeight / 2 + target.offsetHeight / 2);
      }
    });
    await demo.animate(180);

    // Click Archive under grace@example.test (last Archive in the cross-account submenu)
    const graceArchive = submenu.getByRole("menuitem", { name: /Archive/i }).last();
    await demo.clickEl(graceArchive, { label: "move_to_grace_archive", moveMs: 340, pauseAfter: 240 });

    const undoBtn = page.locator(".toasts .toast .action").first();
    await demo.clickEl(undoBtn, { label: "undo_click", moveMs: 440, pauseAfter: 900 });

    await closeClipSession(rec, "clip2_cross_move", eventsMap);
  }

  // CLIP 3: Create automatic rules -> Settings -> Rules -> + New rule -> live typing -> Receipts -> Save
  {
    const rec = await openClipSession(browser, "clip3_rules", { trackers: 3 }, { x: 240, y: 640 });
    const { page, demo } = rec;
    await demo.hold(180);

    const settingsBtn = page.locator('button[aria-label="Settings"]').first();
    await demo.clickEl(settingsBtn, { label: "open_settings", moveMs: 380, pauseAfter: 350 });

    const rulesTab = page.locator("#settings-tab-rules");
    await demo.clickEl(rulesTab, { label: "tab_rules", moveMs: 380, pauseAfter: 420 });

    const newRuleBtn = page.getByRole("button", { name: /New rule/i }).first();
    await demo.clickEl(newRuleBtn, { label: "new_rule_click", moveMs: 380, pauseAfter: 320 });

    const nameInput = page.locator(".editor label.field input.input").first();
    await demo.clickEl(nameInput, { label: "rule_name_focus", moveMs: 320, offsetX: 0.25, pauseAfter: 120 });
    await demo.typeText("Invoices & receipts", { label: "type_rule_name", charMs: 38 });
    await demo.hold(140);

    const condInput = page.locator(".editor fieldset input.input.grow").first();
    await demo.clickEl(condInput, { label: "rule_cond_focus", moveMs: 340, offsetX: 0.25, pauseAfter: 120 });
    await demo.typeText("invoice", { label: "type_rule_cond", charMs: 45 });
    await demo.hold(160);

    const folderBtn = page.locator('.editor fieldset button:has-text("Choose a folder")').first();
    await demo.clickEl(folderBtn, { label: "rule_folder_open", moveMs: 360, pauseAfter: 280 });

    const receiptsOpt = page.locator('[role="option"]').filter({ hasText: /Receipts/i }).first();
    await demo.clickEl(receiptsOpt, { label: "rule_folder_receipts", moveMs: 300, pauseAfter: 260 });

    const saveRuleBtn = page.locator('.editor button[type="submit"]').first();
    await demo.clickEl(saveRuleBtn, { label: "save_rule", moveMs: 360, pauseAfter: 900 });

    await closeClipSession(rec, "clip3_rules", eventsMap);
  }

  // CLIP 4: Custom signatures & safe reply -> Composing -> + New signature -> live type -> Reply -> Send -> 5s Undo Send
  {
    const rec = await openClipSession(browser, "clip4_signatures_reply", { trackers: 3 }, { x: 240, y: 640 });
    const { page, demo } = rec;
    await page.locator('[role="row"]').first().click();
    await page.waitForTimeout(250);
    await ensureCursor(page, 240, 640);
    await demo.hold(150);

    const settingsBtn = page.locator('button[aria-label="Settings"]').first();
    await demo.clickEl(settingsBtn, { label: "open_settings_sig", moveMs: 340, pauseAfter: 300 });

    const composingTab = page.locator("#settings-tab-composing");
    await demo.clickEl(composingTab, { label: "tab_composing", moveMs: 360, pauseAfter: 450 });

    const newSigBtn = page.getByRole("button", { name: /New signature/i }).first();
    await demo.clickEl(newSigBtn, { label: "new_sig_click", moveMs: 380, pauseAfter: 340 });

    const sigNameInput = page.locator(".sheet-body label.field input.input").first();
    await demo.clickEl(sigNameInput, { label: "sig_name_focus", moveMs: 300, offsetX: 0.25, pauseAfter: 100 });
    await demo.typeText("Client replies", { label: "type_sig_name", charMs: 40 });

    const sigEditor = page.locator('.sheet-body .editor-box [contenteditable="true"]').first();
    await demo.clickEl(sigEditor, { label: "sig_body_focus", moveMs: 300, offsetX: 0.2, offsetY: 0.25, pauseAfter: 100 });
    await demo.typeText("Best regards,\nAda Lovelace", { label: "type_sig_body", charMs: 32 });
    await demo.hold(180);

    const doneSigBtn = page.locator(".sheet-foot button.btn.primary").first();
    await demo.clickEl(doneSigBtn, { label: "sig_done", moveMs: 320, pauseAfter: 300 });

    const closeSettingsBtn = page.locator('.dialog header button[aria-label="Close"]').first();
    await demo.clickEl(closeSettingsBtn, { label: "close_settings", moveMs: 340, pauseAfter: 300 });

    const replyBtn = page.locator('.reader > .toolbar button[title^="Reply"]').first();
    await demo.clickEl(replyBtn, { label: "reply_click", moveMs: 340, pauseAfter: 340 });

    const replyEditor = page.locator('.inline-composer [contenteditable="true"]').first();
    await demo.clickEl(replyEditor, { label: "focus_reply_editor", moveMs: 340, offsetX: 0.16, offsetY: 0.14, pauseAfter: 100 });
    await page.keyboard.press("Control+Home");
    await demo.hold(80);
    await demo.typeText("Sounds great — see you Thursday at 2 PM.", { label: "type_reply", charMs: 36 });
    await demo.hold(200);

    const sendBtn = page.locator(".cmdbar button.cmd.primary, .reader > .toolbar.cmd-slot button.primary").first();
    await demo.clickEl(sendBtn, { label: "send_click", moveMs: 380, pauseAfter: 1300 });

    await closeClipSession(rec, "clip4_signatures_reply", eventsMap);
  }

  // CLIP 5: Privacy you can see -> verified badge, blocked remote images, 3 trackers
  {
    const rec = await openClipSession(browser, "clip5_privacy", { trackers: 3 }, { x: 360, y: 180 });
    const { page, demo } = rec;
    await demo.hold(200);

    const rows = page.locator('[role="row"]');
    await demo.clickEl(rows.nth(0), { label: "open_privacy_msg", moveMs: 360, offsetX: 0.38, pauseAfter: 480 });

    const verifiedBadge = page.locator(".reader .verified, .reader [title*='verified' i], .reader [aria-label*='verified' i], .reader .sender-state").first();
    if (await verifiedBadge.count()) {
      await demo.moveToEl(verifiedBadge, { moveMs: 460 });
      await demo.hold(520);
    } else {
      await demo.moveTo(780, 145, 460);
      await demo.hold(520);
    }

    const remoteBarBtn = page.locator(".reader .remote-bar button, .reader .privacy-bar button, .reader .banner button").first();
    if (await remoteBarBtn.count()) {
      await demo.moveToEl(remoteBarBtn, { moveMs: 440 });
      await demo.hold(580);
    } else {
      await demo.moveTo(1060, 205, 440);
      await demo.hold(580);
    }

    const trackerNote = page.locator(".tracker-note").first();
    if (await trackerNote.count()) {
      const { box } = await demo.moveToEl(trackerNote, { moveMs: 440, offsetX: 0.25 });
      boxes.tracker_note = box;
      await demo.hold(1100);
    }

    await closeClipSession(rec, "clip5_privacy", eventsMap);
  }

  // CLIP 6: Global search "planning" -> Enter -> open first result -> Grace Hopper Contact Card
  {
    const rec = await openClipSession(browser, "clip6_search_contacts", { trackers: 3, seedContacts: true }, { x: 460, y: 150 });
    const { page, demo } = rec;
    await demo.hold(180);

    const searchInput = page.locator('input[type="search"]').first();
    await demo.clickEl(searchInput, { label: "search_focus", moveMs: 360, pauseAfter: 120 });
    await demo.typeText("planning", { label: "type_search", charMs: 55 });
    await demo.hold(120);
    const tEnter = demo.now();
    await page.keyboard.press("Enter");
    demo.events.push({ type: "key", label: "search_enter", key: "Enter", t: tEnter });
    await demo.animate(650);

    const rows = page.locator('[role="row"]');
    await demo.clickEl(rows.nth(0), { label: "open_search_result", moveMs: 400, offsetX: 0.36, pauseAfter: 460 });

    const fromBtn = page.locator(".reader button.from-name").first();
    await demo.clickEl(fromBtn, { label: "open_contact_card", moveMs: 420, pauseAfter: 1250 });

    await closeClipSession(rec, "clip6_search_contacts", eventsMap);
  }

  // THEME PLATES: 4 full-bleed 2560x1440 PNGs (Light, Dark, Aire, Brisa)
  const themesDir = path.join(OUT_DIR, "themes");
  fs.mkdirSync(themesDir, { recursive: true });
  for (const [name, colorScheme] of [
    ["light", "light"],
    ["dark", "dark"],
    ["aire", "light"],
    ["brisa", "light"],
  ]) {
    const ctx = await browser.newContext({ viewport: VIEWPORT, deviceScaleFactor: DEVICE_SCALE });
    const page = await ctx.newPage();
    const cdp = await ctx.newCDPSession(page);
    await boot(page, { theme: name, colorScheme, trackers: 3 });
    await page.locator('[role="row"]').first().click();
    await page.waitForTimeout(300);
    await page.screenshot({ path: path.join(themesDir, `theme_${name}.png`), type: "png" });
    await ctx.close();
    console.log(`Captured 2560x1440 theme_${name}.png`);
  }

  fs.writeFileSync(path.join(OUT_DIR, "events.json"), JSON.stringify({ clips: eventsMap, boxes }, null, 2));
  console.log("All 6 live lossless clips + 4 theme plates captured ->", path.join(OUT_DIR, "events.json"));
  await browser.close();
}

run().catch((err) => {
  console.error(err);
  process.exit(1);
});
