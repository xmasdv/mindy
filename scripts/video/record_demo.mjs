import { chromium } from "/work/node_modules/@playwright/test/index.mjs";
import fs from "node:fs";
import path from "node:path";

const OUT_DIR = "/out/clips";
fs.mkdirSync(OUT_DIR, { recursive: true });

const BASE_URL = "http://127.0.0.1:5207";
const VIEWPORT = { width: 1440, height: 900 };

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
        width: 28px;
        height: 28px;
        transform: translate3d(720px, 420px, 0);
        will-change: transform;
        filter: drop-shadow(0 2px 5px rgba(17, 24, 32, 0.35));
      }
      .mindy-cursor-ripple {
        position: fixed;
        top: 0;
        left: 0;
        width: 36px;
        height: 36px;
        margin-left: -18px;
        margin-top: -18px;
        border-radius: 9999px;
        border: 2.5px solid #0A7F7D;
        background: rgba(10, 127, 125, 0.16);
        pointer-events: none;
        transform: translate3d(0, 0, 0) scale(0.2);
        opacity: 0;
        animation: mindy-ripple-pop 360ms cubic-bezier(0.22, 1, 0.36, 1) forwards;
      }
      @keyframes mindy-ripple-pop {
        0% { transform: translate3d(var(--rx), var(--ry), 0) scale(0.25); opacity: 0.85; }
        100% { transform: translate3d(var(--rx), var(--ry), 0) scale(1.15); opacity: 0; }
      }
    \`;
    document.head.appendChild(style);

    const root = document.createElement("div");
    root.id = "mindy-demo-cursor-root";
    root.innerHTML = \`
      <div id="mindy-demo-cursor">
        <svg viewBox="0 0 28 28" width="28" height="28" fill="none" xmlns="http://www.w3.org/2000/svg">
          <path d="M5 3.5L22.5 14.5L14.2 16.4L10.4 24L5 3.5Z"
                fill="#111820" stroke="#FFFFFF" stroke-width="2" stroke-linejoin="round"/>
        </svg>
      </div>
    \`;
    document.documentElement.appendChild(root);
  })();
`;

async function ensureCursor(page, x = 720, y = 420) {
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

class DemoSession {
  constructor(page, clipId, initialPos = { x: 720, y: 420 }) {
    this.page = page;
    this.clipId = clipId;
    this.pos = { ...initialPos };
    this.t0 = Date.now();
    this.events = [];
  }

  now() {
    return Number(((Date.now() - this.t0) / 1000).toFixed(3));
  }

  resetClock() {
    this.t0 = Date.now();
    this.events = [];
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

  async moveTo(targetX, targetY, ms = 440) {
    const startX = this.pos.x;
    const startY = this.pos.y;
    const steps = Math.max(12, Math.round(ms / 16));
    const stepMs = ms / steps;
    for (let i = 1; i <= steps; i++) {
      const u = easeInOutCubic(i / steps);
      const cx = startX + (targetX - startX) * u;
      const cy = startY + (targetY - startY) * u;
      await this.page.mouse.move(cx, cy);
      await this.setCursorDom(cx, cy);
      await this.page.waitForTimeout(stepMs);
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

  async clickEl(locator, { label, moveMs = 420, offsetX = 0.5, offsetY = 0.5, button = "left", modifiers = [], pauseBefore = 55, pauseAfter = 180 } = {}) {
    const { x, y, box } = await this.moveToEl(locator, { moveMs, offsetX, offsetY });
    if (pauseBefore > 0) await this.page.waitForTimeout(pauseBefore);
    for (const m of modifiers) await this.page.keyboard.down(m);
    await this.triggerRipple(x, y);
    const t = this.now();
    await this.page.mouse.click(x, y, { button });
    for (const m of [...modifiers].reverse()) await this.page.keyboard.up(m);
    this.events.push({ type: "click", label, t, x: Math.round(x), y: Math.round(y), button });
    if (pauseAfter > 0) await this.page.waitForTimeout(pauseAfter);
    return { x, y, box, t };
  }

  async typeText(text, { label, charMs = 44 } = {}) {
    const tStart = this.now();
    const keyTimes = [];
    for (let i = 0; i < text.length; i++) {
      const ch = text[i];
      const t = this.now();
      keyTimes.push(t);
      await this.page.keyboard.type(ch, { delay: 0 });
      const jitter = (i % 3 === 0 ? 10 : i % 2 === 0 ? -5 : 4);
      await this.page.waitForTimeout(Math.max(24, charMs + jitter));
    }
    const tEnd = this.now();
    this.events.push({ type: "type", label, text, tStart, tEnd, keyTimes });
    return { tStart, tEnd };
  }

  async wait(ms) {
    await this.page.waitForTimeout(ms);
  }
}

// ---------------------------------------------------------------------------
// App boot with Tauri IPC mock shim
// ---------------------------------------------------------------------------

async function boot(page, { theme = "light", colorScheme = "light", locale = "en", trackers = 3, seedContacts = true } = {}) {
  page.on("pageerror", (err) => console.error("PAGEERROR:", err.message));
  await page.emulateMedia({ colorScheme, reducedMotion: "no-preference" });
  await page.addInitScript(({ selectedTheme, selectedLocale, trackersCount, wantContacts }) => {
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
    Object.defineProperty(window, "__TAURI_EVENT_PLUGIN_INTERNALS__", { value: { unregisterListener: () => {} }, configurable: true });
  }, {
    selectedTheme: theme,
    selectedLocale: locale,
    trackersCount: trackers,
    wantContacts: seedContacts,
  });

  await page.goto(BASE_URL + "/");
  await page.locator('[role="row"]').first().waitFor({ state: "visible", timeout: 15000 });
  await page.waitForTimeout(350);
  await page.evaluate(() => document.fonts.ready);
}

async function openRecordedClip(browser, clipName, bootOpts, initialCursor = { x: 720, y: 420 }) {
  const ctx = await browser.newContext({
    viewport: VIEWPORT,
    deviceScaleFactor: 1,
    recordVideo: { dir: OUT_DIR, size: VIEWPORT },
  });
  const page = await ctx.newPage();
  const videoObj = page.video();
  await boot(page, bootOpts);
  await ensureCursor(page, initialCursor.x, initialCursor.y);
  const demo = new DemoSession(page, clipName, initialCursor);
  return { ctx, page, videoObj, demo };
}

async function closeRecordedClip({ ctx, videoObj, demo }, clipName, eventsMap) {
  const totalS = demo.now();
  await ctx.close();
  const rawPath = await videoObj.path();
  const destPath = path.join(OUT_DIR, `${clipName}.webm`);
  if (fs.existsSync(destPath)) fs.unlinkSync(destPath);
  fs.renameSync(rawPath, destPath);
  eventsMap[clipName] = {
    file: `${clipName}.webm`,
    duration_s: totalS,
    events: demo.events,
  };
  console.log(`Recorded ${clipName}.webm (${totalS.toFixed(2)}s, ${demo.events.length} events)`);
}

// ---------------------------------------------------------------------------
// 6 Live Interactive Clips
// ---------------------------------------------------------------------------

async function run() {
  const browser = await chromium.launch({ headless: true });
  const eventsMap = {};

  // CLIP 1: Unified inbox -> All inboxes click -> hover rows -> open message -> Flagged
  {
    const rec = await openRecordedClip(browser, "clip1_unified", { trackers: 3 }, { x: 520, y: 340 });
    const { page, demo } = rec;
    // Start on Ada Lovelace's single Inbox so clicking "All inboxes" shows the unified jump
    const inboxNav = page.getByRole("treeitem", { name: /^Inbox$/i }).or(page.getByRole("button", { name: /^Inbox$/i })).first();
    if (await inboxNav.count()) {
      await inboxNav.click();
      await page.waitForTimeout(250);
    }
    await ensureCursor(page, 480, 320);
    demo.resetClock();
    await demo.wait(250);

    const allNav = page.getByRole("button", { name: /All inboxes/i }).or(page.getByRole("treeitem", { name: /All inboxes/i })).first();
    await demo.clickEl(allNav, { label: "all_inboxes", moveMs: 480, pauseAfter: 550 });

    const rows = page.locator('[role="row"]');
    await demo.moveToEl(rows.nth(0), { moveMs: 360, offsetX: 0.45, offsetY: 0.5 });
    await demo.wait(260);
    await demo.moveToEl(rows.nth(1), { moveMs: 320, offsetX: 0.45, offsetY: 0.5 });
    await demo.wait(260);
    await demo.clickEl(rows.nth(0), { label: "open_msg_1", moveMs: 320, offsetX: 0.35, offsetY: 0.5, pauseAfter: 900 });

    const flaggedNav = page.getByRole("button", { name: /Flagged/i }).or(page.getByRole("treeitem", { name: /Flagged/i })).first();
    await demo.clickEl(flaggedNav, { label: "flagged_filter", moveMs: 520, pauseAfter: 1200 });

    await closeRecordedClip(rec, "clip1_unified", eventsMap);
  }

  // CLIP 2: Multi-select 3 rows -> right-click context menu -> Archive -> Undo toast -> Undo click
  {
    const rec = await openRecordedClip(browser, "clip2_organize", { trackers: 3 }, { x: 460, y: 160 });
    const { page, demo } = rec;
    demo.resetClock();
    await demo.wait(200);

    const rows = page.locator('[role="row"]');
    await demo.clickEl(rows.nth(0), { label: "select_row_0", moveMs: 340, offsetX: 0.35, pauseAfter: 240 });
    await demo.clickEl(rows.nth(1), { label: "ctrl_select_1", moveMs: 280, offsetX: 0.35, modifiers: ["Control"], pauseAfter: 240 });
    await demo.clickEl(rows.nth(2), { label: "ctrl_select_2", moveMs: 280, offsetX: 0.35, modifiers: ["Control"], pauseAfter: 350 });

    await demo.clickEl(rows.nth(1), { label: "context_menu", moveMs: 300, offsetX: 0.52, button: "right", pauseAfter: 550 });

    const archiveItem = page.locator('[role="menuitem"]').filter({ hasText: /Archive/i }).first();
    await demo.clickEl(archiveItem, { label: "archive_click", moveMs: 440, pauseAfter: 950 });

    const undoBtn = page.locator(".toasts .toast .action").first();
    await demo.clickEl(undoBtn, { label: "undo_click", moveMs: 500, pauseAfter: 1050 });

    await closeRecordedClip(rec, "clip2_organize", eventsMap);
  }

  // CLIP 3: Privacy reader — open message -> glide across verified badge, blocked images banner, tracker notice
  {
    const rec = await openRecordedClip(browser, "clip3_privacy", { trackers: 3 }, { x: 380, y: 200 });
    const { page, demo } = rec;
    demo.resetClock();
    await demo.wait(200);

    const rows = page.locator('[role="row"]');
    await demo.clickEl(rows.nth(0), { label: "open_privacy_msg", moveMs: 360, offsetX: 0.38, pauseAfter: 550 });

    const verifiedBadge = page.locator(".reader .verified, .reader [title*='verified' i], .reader [aria-label*='verified' i], .reader .sender-state").first();
    if (await verifiedBadge.count()) {
      await demo.moveToEl(verifiedBadge, { moveMs: 520 });
      await demo.wait(550);
    } else {
      await demo.moveTo(860, 152, 520);
      await demo.wait(550);
    }

    const remoteBarBtn = page.locator(".reader .remote-bar button, .reader .privacy-bar button, .reader .banner button").first();
    if (await remoteBarBtn.count()) {
      await demo.moveToEl(remoteBarBtn, { moveMs: 480 });
      await demo.wait(650);
    } else {
      await demo.moveTo(1180, 215, 480);
      await demo.wait(650);
    }

    const trackerNote = page.locator(".tracker-note").first();
    if (await trackerNote.count()) {
      await demo.moveToEl(trackerNote, { moveMs: 480, offsetX: 0.25 });
      await demo.wait(1100);
    }

    await closeRecordedClip(rec, "clip3_privacy", eventsMap);
  }

  // CLIP 4: Inline reply -> live character-by-character typing -> Send -> 5s Undo Send countdown
  {
    const rec = await openRecordedClip(browser, "clip4_reply", { trackers: 3 }, { x: 640, y: 120 });
    const { page, demo } = rec;
    await page.locator('[role="row"]').first().click();
    await page.waitForTimeout(300);
    await ensureCursor(page, 620, 140);
    demo.resetClock();
    await demo.wait(200);

    const replyBtn = page.locator('.reader > .toolbar button[title^="Reply"]').first();
    await demo.clickEl(replyBtn, { label: "reply_click", moveMs: 400, pauseAfter: 400 });

    const editor = page.locator('.inline-composer [contenteditable="true"]').first();
    await demo.clickEl(editor, { label: "focus_editor", moveMs: 420, offsetX: 0.16, offsetY: 0.12, pauseAfter: 120 });
    await page.keyboard.press("Control+Home");
    await demo.wait(100);

    await demo.typeText("Sounds great — let's meet Thursday at 2 PM.", { label: "type_reply", charMs: 42 });
    await demo.wait(380);

    const sendBtn = page.locator(".cmdbar button.cmd.primary, .reader > .toolbar.cmd-slot button.primary").first();
    await demo.clickEl(sendBtn, { label: "send_click", moveMs: 460, pauseAfter: 2300 });

    await closeRecordedClip(rec, "clip4_reply", eventsMap);
  }

  // CLIP 5: Global search live typing "planning" -> Enter -> open first result -> click Grace Hopper -> Contact Card
  {
    const rec = await openRecordedClip(browser, "clip5_search_contacts", { trackers: 3, seedContacts: true }, { x: 520, y: 160 });
    const { page, demo } = rec;
    demo.resetClock();
    await demo.wait(200);

    const searchInput = page.locator('input[type="search"]').first();
    await demo.clickEl(searchInput, { label: "search_focus", moveMs: 400, pauseAfter: 150 });
    await demo.typeText("planning", { label: "type_search", charMs: 65 });
    await demo.wait(120);
    const tEnter = demo.now();
    await page.keyboard.press("Enter");
    demo.events.push({ type: "key", label: "search_enter", key: "Enter", t: tEnter });
    await demo.wait(850);

    const rows = page.locator('[role="row"]');
    await demo.clickEl(rows.nth(0), { label: "open_search_result", moveMs: 440, offsetX: 0.36, pauseAfter: 500 });

    const fromBtn = page.locator(".reader button.from-name").first();
    await demo.clickEl(fromBtn, { label: "open_contact_card", moveMs: 480, pauseAfter: 1450 });

    await closeRecordedClip(rec, "clip5_search_contacts", eventsMap);
  }

  fs.writeFileSync(path.join(OUT_DIR, "events.json"), JSON.stringify(eventsMap, null, 2));
  console.log("All 5 live interactive clips recorded ->", path.join(OUT_DIR, "events.json"));
  await browser.close();
}

run().catch((err) => {
  console.error(err);
  process.exit(1);
});
