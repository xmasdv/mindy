import { inflateSync } from "node:zlib";
import { expect, test, type Page } from "@playwright/test";

interface ThemeCase {
  name: string;
  pref: "light" | "dark" | "brisa" | "aire" | "cristal";
  palette: "light" | "dark" | "brisa" | "aire" | "cristal";
  scheme: "light" | "dark";
  colorScheme?: "light" | "dark";
}

const THEMES: readonly ThemeCase[] = [
  { name: "light", pref: "light", palette: "light", scheme: "light" },
  { name: "dark", pref: "dark", palette: "dark", scheme: "dark" },
  { name: "brisa", pref: "brisa", palette: "brisa", scheme: "light" },
  { name: "aire", pref: "aire", palette: "aire", scheme: "light" },
  { name: "cristal-light", pref: "cristal", palette: "cristal", scheme: "light", colorScheme: "light" },
  { name: "cristal-dark", pref: "cristal", palette: "cristal", scheme: "dark", colorScheme: "dark" },
];

/** Fixed clock so mock message timestamps and date groups stay identical across runs. */
const FIXED_NOW = new Date("2026-06-15T14:00:00Z");

/**
 * Boot Mindy in deterministic browser mode with a minimal Tauri IPC shim backed by `/src/lib/mock.ts`
 * so native window controls render enabled (allowing real close-button `:hover` verification) with
 * zero changes to production code.
 */
async function bootMindy(page: Page, theme: ThemeCase, tauriShim = true, locale: "en" | "es-419" = "en"): Promise<void> {
  await page.clock.setFixedTime(FIXED_NOW);
  if (theme.colorScheme) {
    await page.emulateMedia({ colorScheme: theme.colorScheme });
  }
  // Playwright injects init scripts into every frame, including the sandboxed about:srcdoc message iframe, which logs harmless "Blocked script execution" messages.
  await page.addInitScript(({ selectedTheme, useTauriShim, selectedLocale }: { selectedTheme: ThemeCase["pref"]; useTauriShim: boolean; selectedLocale: "en" | "es-419" }) => {
    localStorage.clear();
    localStorage.setItem("mindy.ui.theme", selectedTheme);
    localStorage.setItem("mindy.ui.locale", selectedLocale);
    if (!useTauriShim) return;

    const mockPath = "/src/lib/mock.ts";
    const mockPromise = import(mockPath) as Promise<{ mockInvoke: (cmd: string, args: Record<string, unknown>) => Promise<unknown> }>;
    let callbackId = 1;

    const internals = {
      metadata: {
        currentWindow: { label: "main" },
        currentWebview: { windowLabel: "main", label: "main" },
      },
      transformCallback: () => callbackId++,
      unregisterCallback: () => {},
      convertFileSrc: (path: string) => path,
      invoke: async (cmd: string, args: Record<string, unknown> = {}) => {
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
            return "1.0.0";
          case "updater_configured":
            return false;
          case "read_language":
            return selectedLocale;
          default: {
            const { mockInvoke } = await mockPromise;
            return await mockInvoke(cmd, args);
          }
        }
      },
    };

    Object.defineProperty(window, "__TAURI_INTERNALS__", {
      value: internals,
      configurable: true,
    });
    Object.defineProperty(window, "__TAURI_EVENT_PLUGIN_INTERNALS__", {
      value: { unregisterListener: () => {} },
      configurable: true,
    });
  }, { selectedTheme: theme.pref, useTauriShim: tauriShim, selectedLocale: locale });

  await page.goto("/");
  await expect(page.locator("html")).toHaveAttribute("data-palette", theme.palette);
  await expect(page.locator("html")).toHaveAttribute("data-theme", theme.scheme);
  await expect(page.getByText("Quarterly planning notes").first()).toBeVisible();
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
  await page.evaluate(() => document.fonts.ready);
}

async function openSampleMessage(page: Page): Promise<void> {
  await page.getByText("Quarterly planning notes").first().click();
  await expect(page.locator(".reader h2.subject")).toHaveText("Quarterly planning notes");
  const frame = page.locator(".reader iframe");
  await expect(frame).toBeVisible();
  await page.waitForFunction(() => {
    const el = document.querySelector(".reader iframe") as HTMLIFrameElement | null;
    return !!el && !!el.contentDocument?.body?.textContent?.trim() && el.getBoundingClientRect().height > 60;
  });
}

/** The blue keyboard-cursor ring of the message list, read from the row the cursor is on. */
async function cursorRing(page: Page): Promise<string> {
  return page.evaluate(() => {
    const row = document.querySelector(".row.cursor");
    return row ? getComputedStyle(row).boxShadow : "no cursor row";
  });
}

test.describe("message list keyboard cursor ring", () => {
  test("shows only while navigating with the arrow keys, never after a mouse click", async ({ page }) => {
    await bootMindy(page, THEMES[0]);
    const rows = page.locator('.list [role="row"]');
    // The keyboard ring is a 2px inset; a cursor row without it has none or the 1px grey edge.
    const blue = "0px 0px 0px 2px inset";

    await rows.nth(0).click();
    expect(await cursorRing(page)).not.toContain(blue);

    await page.keyboard.press("ArrowDown");
    expect(await cursorRing(page)).toContain(blue);

    // Keyboard first, then the mouse: the clicked row must not keep the ring.
    await rows.nth(3).click();
    expect(await cursorRing(page)).not.toContain(blue);

    // Other keys (Delete, shortcuts) do not bring the ring back for a mouse user.
    await rows.nth(1).click({ modifiers: ["Control"] });
    expect(await cursorRing(page)).not.toContain(blue);
    await page.keyboard.press("Escape");
    await rows.nth(2).click();
    expect(await cursorRing(page)).not.toContain(blue);

    // The next-message shortcut (J) is keyboard navigation too: the ring comes back, and leaves on the next click.
    await page.keyboard.press("j");
    expect(await cursorRing(page)).toContain(blue);
    await rows.nth(0).click();
    expect(await cursorRing(page)).not.toContain(blue);
  });
});

test.describe("composer Tab from Subject and quoted original removal", () => {
  test("Tab from Subject lands in the editor body in inline reply", async ({ page }) => {
    await bootMindy(page, THEMES[0]);
    await openSampleMessage(page);

    await page.locator('.reader > .toolbar button[title^="Reply ("]').click();
    await expect(page.locator(".inline-composer")).toBeVisible();
    const inlineBody = page.locator('.inline-composer [role="textbox"].prose');
    await expect(inlineBody).toBeVisible();
    // Wait for ComposeController.handleEditorReady's initial rAF focus to settle before moving focus to Subject.
    await expect(inlineBody).toBeFocused();
    await page.getByRole("button", { name: "Format" }).click();
    await expect(page.getByRole("toolbar", { name: "Formatting" })).toBeVisible();

    const inlineSubject = page.locator(".inline-composer .subject-line");
    await inlineSubject.focus();
    await page.keyboard.press("Tab");
    // Read at once, not retried: the body must have focus as soon as Tab is handled, not a frame later.
    const inlineFocused = await page.evaluate(() => {
      const el = document.activeElement;
      return !!el?.classList.contains("prose") && el.getAttribute("role") === "textbox";
    });
    expect(inlineFocused).toBe(true);
  });

  test("Tab from Subject lands in the editor body in window Composer", async ({ page, context }) => {
    await bootMindy(page, THEMES[0]);

    const [composePage] = await Promise.all([
      context.waitForEvent("page"),
      page.getByRole("button", { name: "Compose" }).click(),
    ]);
    await composePage.waitForLoadState("domcontentloaded");
    expect(composePage.url()).toContain("/compose");
    await expect(page.locator("dialog")).toHaveCount(0);

    const subject = composePage.locator("input.subject");
    await expect(subject).toBeVisible();
    const body = composePage.getByRole("textbox", { name: "Message body" });
    await expect(body).toBeVisible();
    // Wait for ComposeController.handleEditorReady's initial rAF focus to settle on To before moving focus to Subject.
    await expect(composePage.getByLabel("To")).toBeFocused();
    await subject.focus();
    await composePage.keyboard.press("Tab");
    const windowFocused = await composePage.evaluate(() => {
      const el = document.activeElement;
      return !!el?.classList.contains("prose") && el.getAttribute("role") === "textbox";
    });
    expect(windowFocused).toBe(true);
    await composePage.close();
  });

  test("clicking Remove original in inline reply removes the original section and leaves no quote in the editor", async ({ page }) => {
    await bootMindy(page, THEMES[0]);
    await openSampleMessage(page);

    await page.locator('.reader > .toolbar button[title^="Reply ("]').click();
    const orig = page.getByRole("region", { name: "Original message" });
    await expect(orig).toBeVisible();

    await orig.getByRole("button", { name: "Remove original" }).click();
    await expect(orig).toBeHidden();
    await expect(page.locator(".inline-composer [data-mindy-quote]")).toHaveCount(0);
  });
});

test.describe("composer inline image paste and resize", () => {
  test("pasting a PNG file inserts an inline image and size presets update its width", async ({ page, context }) => {
    await bootMindy(page, THEMES[0]);

    const [composePage] = await Promise.all([
      context.waitForEvent("page"),
      page.getByRole("button", { name: "Compose" }).click(),
    ]);
    await composePage.waitForLoadState("domcontentloaded");

    const textbox = composePage.locator('[role="textbox"].prose');
    await expect(textbox).toBeVisible();
    await textbox.click();

    // A real 1200x600 PNG, like a wide screenshot, pasted from the clipboard.
    await textbox.evaluate(async (el) => {
      const canvas = document.createElement("canvas");
      canvas.width = 1200;
      canvas.height = 600;
      const g = canvas.getContext("2d")!;
      g.fillStyle = "#3366cc";
      g.fillRect(0, 0, 1200, 600);
      const blob = await new Promise<Blob>((done) => canvas.toBlob((b) => done(b!), "image/png"));
      const file = new File([blob], "screenshot.png", { type: "image/png" });
      const dt = new DataTransfer();
      dt.items.add(file);
      el.dispatchEvent(new ClipboardEvent("paste", { bubbles: true, cancelable: true, clipboardData: dt }));
    });

    const img = composePage.locator('.prose img[src^="data:"]');
    await expect(img).toHaveCount(1);
    // It goes in at mail-body width, not at full size, with its proportions.
    await expect(img).toHaveAttribute("width", "600");
    await expect(img).toHaveAttribute("height", "300");

    await img.click();
    const sizeGroup = composePage.getByRole("group", { name: "Image size" });
    await expect(sizeGroup).toBeVisible();
    await sizeGroup.getByRole("button", { name: "Small" }).click();
    await expect(img).toHaveAttribute("width", "300");
    await expect(img).toHaveAttribute("height", "150");
    await sizeGroup.getByRole("button", { name: "Original" }).click();
    await expect(img).toHaveAttribute("width", "1200");
    await expect(img).toHaveAttribute("height", "600");
    // The editor never shows it wider than the body (CSS), whatever its width attribute says.
    const shown = await img.evaluate((el) => ({ img: el.getBoundingClientRect().width, body: el.closest(".prose")!.getBoundingClientRect().width }));
    expect(shown.img).toBeLessThanOrEqual(shown.body);
    await composePage.close();
  });
});

for (const theme of THEMES) {
  test.describe(`theme: ${theme.name}`, () => {
    test(`inbox and reader layout (${theme.name})`, async ({ page }) => {
      await bootMindy(page, theme);
      await openSampleMessage(page);

      // Transparent title bar: controls overlay keeps transparent background over the top edge.
      const controlsBg = await page
        .getByRole("toolbar", { name: "Window controls" })
        .evaluate((el) => getComputedStyle(el).backgroundColor);
      expect(controlsBg).toBe("rgba(0, 0, 0, 0)");

      // Reader toolbar leaves 128px end padding so actions stay clear of the window controls.
      const toolbarPad = await page
        .locator(".reader > .toolbar:not([hidden])")
        .evaluate((el) => getComputedStyle(el).paddingInlineEnd);
      expect(toolbarPad).toBe("128px");

      await expect(page).toHaveScreenshot(`inbox-reader-${theme.name}.png`);
    });

    test(`flush inline composer and 3-line original clamp (${theme.name})`, async ({ page }) => {
      await bootMindy(page, theme);
      await openSampleMessage(page);

      await page.locator('.reader > .toolbar button[title^="Reply ("]').click();
      await expect(page.locator(".reader > .toolbar.cmd-slot")).toBeVisible();
      await expect(page.locator(".orig .clamp")).toBeVisible();

      // Portaled command bar preserves window-control clearance so Discard never slides under Close.
      const cmdSlotPad = await page
        .locator(".reader > .toolbar.cmd-slot")
        .evaluate((el) => getComputedStyle(el).paddingInlineEnd);
      expect(cmdSlotPad).toBe("128px");

      // Collapsed original quote enforces a real 3-line clamp.
      const clampMetrics = await page.locator(".orig .clamp").evaluate((el) => {
        const s = getComputedStyle(el);
        return {
          lineClamp: s.webkitLineClamp || s.getPropertyValue("line-clamp"),
          overflows: el.scrollHeight > el.clientHeight,
        };
      });
      expect(clampMetrics.lineClamp).toBe("3");
      expect(clampMetrics.overflows).toBe(true);

      await expect(page.locator("html")).toHaveAttribute("data-theme", theme.scheme);
      const flushStyles = await page.locator(".inline-composer").evaluate((el) => {
        const st = getComputedStyle(el);
        return { borderWidth: st.borderTopWidth, radius: st.borderTopLeftRadius, overflowY: st.overflowY };
      });
      expect(flushStyles).toEqual({ borderWidth: "0px", radius: "0px", overflowY: "visible" });

      // Remove blinking caret from the focused editor for deterministic screenshots.
      await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
      await expect(page).toHaveScreenshot(`inline-reply-${theme.name}.png`);
    });

    test(`window close button red hover (${theme.name})`, async ({ page }) => {
      await bootMindy(page, theme);

      const controls = page.getByRole("toolbar", { name: "Window controls" });
      const closeBtn = controls.getByRole("button", { name: "Close" });
      await expect(closeBtn).toBeEnabled();
      await closeBtn.hover();

      const hovered = await closeBtn.evaluate((el) => {
        const s = getComputedStyle(el);
        return { bg: s.backgroundColor, color: s.color };
      });
      expect(hovered.bg).toBe("rgb(232, 17, 35)");
      expect(hovered.color).toBe("rgb(255, 255, 255)");

      await expect(controls).toHaveScreenshot(`window-controls-close-hover-${theme.name}.png`);
    });

    test(`settings appearance screen (${theme.name})`, async ({ page }) => {
      await bootMindy(page, theme);

      await page.getByRole("button", { name: "Settings" }).click();
      await page.locator("#settings-tab-appearance").click();
      await expect(page.getByRole("radiogroup", { name: "Theme" })).toBeVisible();
      await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());

      await expect(page).toHaveScreenshot(`settings-appearance-${theme.name}.png`);
    });
  });
}

test("compose via Ctrl+N, Compose while inline reply is open, and inline pop-out to window", async ({ page, context }) => {
  await bootMindy(page, THEMES[0], false);

  // 1. Ctrl+N opens /compose in a separate window/tab without any modal over the app.
  const [composePage] = await Promise.all([
    context.waitForEvent("page"),
    page.keyboard.press("Control+n"),
  ]);

  await composePage.waitForLoadState("domcontentloaded");
  expect(composePage.url()).toContain("/compose");
  await expect(page.locator("dialog")).toHaveCount(0);

  const subject = composePage.locator("input.subject");
  await expect(subject).toBeVisible();
  const body = composePage.getByRole("textbox", { name: "Message body" });
  await expect(body).toBeVisible();

  // Wait for ComposeController.handleEditorReady's initial rAF focus to settle on To before moving focus to Subject.
  await expect(composePage.getByLabel("To")).toBeFocused();
  await subject.focus();
  await composePage.keyboard.press("Tab");
  await expect(body).toBeFocused();
  await composePage.close();

  // Open a message and start an inline reply (non-modal).
  await openSampleMessage(page);
  await page.locator('.reader > .toolbar button[title^="Reply ("]').click();
  await expect(page.locator(".inline-composer")).toBeVisible();

  // 2. Clicking the sidebar Compose button while an inline reply is open opens /compose.
  const [composeFromInline] = await Promise.all([
    context.waitForEvent("page"),
    page.getByRole("button", { name: "Compose" }).click(),
  ]);
  await composeFromInline.waitForLoadState("domcontentloaded");
  expect(composeFromInline.url()).toContain("/compose");
  await expect(composeFromInline.locator("input.subject")).toBeVisible();
  await composeFromInline.close();

  // 3. Pop-out ("Open in window") hands the inline reply state to /compose and closes inline only after ACK.
  const inlineBody = page.locator('.inline-composer [role="textbox"].prose');
  await inlineBody.click();
  await inlineBody.type("Handed off reply");
  await page.getByRole("button", { name: "More actions" }).click();
  const [poppedPage] = await Promise.all([
    context.waitForEvent("page"),
    page.getByRole("menuitem", { name: "Open in window" }).click(),
  ]);
  await poppedPage.waitForLoadState("domcontentloaded");
  expect(poppedPage.url()).toContain("/compose");
  await expect(poppedPage.locator('.prose')).toContainText("Handed off reply");
  await expect(page.locator(".inline-composer")).toHaveCount(0);
  await poppedPage.close();
});

test.describe("quick filter open row", () => {
  test("hides an open read unflagged row without attachments when switching to Unread, Flagged, or With attachments", async ({ page }) => {
    await bootMindy(page, THEMES[0]);
    const filters = page.getByRole("group", { name: "Quick filters" });
    const rows = page.locator('.list [role="row"]');
    const targetSubject = "Security alert: new sign-in";
    const targetRow = rows.filter({ hasText: targetSubject }).first();
    const rowText = (await targetRow.innerText()).match(/sample message \d+/)?.[0];
    expect(rowText).toBeTruthy();

    await targetRow.click();
    await expect(page.locator(".reader h2.subject")).toHaveText(targetSubject);

    for (const chip of ["Unread", "Flagged", "With attachments"] as const) {
      await filters.getByRole("button", { name: chip }).click();
      await expect(rows.filter({ hasText: rowText! })).toHaveCount(0);
      await expect(page.locator(".reader h2.subject")).toHaveCount(0);
    }
  });

  test("With attachments shows matching messages in both unified and single-folder views", async ({ page }) => {
    await bootMindy(page, THEMES[0]);
    const filters = page.getByRole("group", { name: "Quick filters" });
    const rows = page.locator('.list [role="row"]');

    // Unified inbox (default view): clicking "With attachments" keeps attachment rows visible.
    const totalUnified = await rows.count();
    expect(totalUnified).toBeGreaterThan(0);
    await filters.getByRole("button", { name: "With attachments" }).click();
    const unifiedWithAttachments = await rows.count();
    expect(unifiedWithAttachments).toBeGreaterThan(0);
    expect(unifiedWithAttachments).toBeLessThan(totalUnified);

    // Switch to a single account's Inbox and verify "With attachments" also shows attachment rows.
    await filters.getByRole("button", { name: "All" }).click();
    await page.getByRole("treeitem", { name: /Inbox/i }).first().click();
    await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
    const totalFolder = await rows.count();
    expect(totalFolder).toBeGreaterThan(0);
    await filters.getByRole("button", { name: "With attachments" }).click();
    const folderWithAttachments = await rows.count();
    expect(folderWithAttachments).toBeGreaterThan(0);
    expect(folderWithAttachments).toBeLessThan(totalFolder);
  });
});

test("single-click opens side reader and double-click opens message in /message window", async ({ page, context }) => {
  for (const themeName of ["light", "aire"] as const) {
    const theme = THEMES.find((t) => t.name === themeName)!;
    await bootMindy(page, theme);

    const row = page.locator('[role="row"]').first();
    await expect(row).toBeVisible();
    const subjectText = (await row.locator(".subject").textContent())?.trim() ?? "";

    // Single click opens in the side reader without opening a new page.
    await row.click();
    await expect(page.locator(".reader h2.subject")).toHaveText(subjectText);
    expect(context.pages()).toHaveLength(1);

    // Double-click opens /message in a new window/page showing that same message.
    const [msgPage] = await Promise.all([
      context.waitForEvent("page"),
      row.dblclick(),
    ]);
    await msgPage.waitForLoadState("domcontentloaded");
    expect(msgPage.url()).toContain("/message");
    await expect(msgPage.locator(".reader h2.subject")).toHaveText(subjectText);
    await expect(msgPage.locator('.reader > .toolbar button[title^="Reply ("]')).toBeEnabled();

    if (process.env.MINDY_MSG_SHOT_DIR) {
      await msgPage.screenshot({ path: `${process.env.MINDY_MSG_SHOT_DIR}/message-window-${theme.name}.png` });
    }
    await msgPage.close();
  }
});

test("Reply from /message window opens prefilled /compose window", async ({ page, context }) => {
  await bootMindy(page, THEMES[0]);

  const row = page.locator('[role="row"]').first();
  await expect(row).toBeVisible();
  const subjectText = (await row.locator(".subject").textContent())?.trim() ?? "";

  const [msgPage] = await Promise.all([
    context.waitForEvent("page"),
    row.dblclick(),
  ]);
  await msgPage.waitForLoadState("domcontentloaded");
  await expect(msgPage.locator(".reader h2.subject")).toHaveText(subjectText);

  const senderEmail = (await msgPage.locator(".reader .from-line").first().innerText()).match(/[\w.+-]+@[\w.-]+\.\w+/)?.[0] ?? "";
  expect(senderEmail).not.toBe("");

  const replyBtn = msgPage.locator('.reader > .toolbar button[title^="Reply ("]');
  await expect(replyBtn).toBeEnabled();

  const [composePage] = await Promise.all([
    context.waitForEvent("page"),
    replyBtn.click(),
  ]);
  await composePage.waitForLoadState("domcontentloaded");
  expect(composePage.url()).toContain("/compose");

  await expect(composePage.locator("input.subject")).toHaveValue(`Re: ${subjectText}`);
  await expect(composePage.getByLabel("To")).toHaveValue(new RegExp(senderEmail.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")));
  await expect(composePage.locator(".prose [data-mindy-quote]")).toHaveCount(1);

  await composePage.close();
  await msgPage.close();
});

test.describe("pane edges, minimum width layout, and dialog scroll", () => {
  test("list at rest (no scrolling) reports overflow and paints the bottom fade overlay across all 6 themes", async ({ page }) => {
    function sample1x1Rgb(png: Buffer): [number, number, number] {
      let offset = 8;
      const idats: Buffer[] = [];
      while (offset < png.length) {
        const len = png.readUInt32BE(offset);
        const type = png.toString("ascii", offset + 4, offset + 8);
        if (type === "IDAT") idats.push(png.subarray(offset + 8, offset + 8 + len));
        offset += 12 + len;
      }
      const raw = inflateSync(Buffer.concat(idats));
      return [raw[1], raw[2], raw[3]];
    }

    for (const theme of THEMES) {
      await page.setViewportSize({ width: 1280, height: 800 });
      await bootMindy(page, theme);

      const list = page.locator(".pane .list");
      await expect(list).toHaveAttribute("data-can-scroll", "true");
      await expect(list).toHaveAttribute("data-overflow-end", "true");

      const afterStyle = await list.evaluate((el) => {
        const s = getComputedStyle(el, "::after");
        return {
          display: s.display,
          position: s.position,
          opacity: s.opacity,
          height: s.height,
          backgroundImage: s.backgroundImage,
        };
      });
      expect(afterStyle.display).toBe("block");
      expect(afterStyle.position).toBe("sticky");
      expect(afterStyle.opacity).toBe("1");
      expect(parseFloat(afterStyle.height)).toBeGreaterThanOrEqual(24);
      expect(afterStyle.backgroundImage).toContain("linear-gradient");

      // Prove pixels in the bottom 30px of .list actually differ with vs without ::after,
      // and when an opaque avatar intersects the bottom zone, verify its sampled pixel fades toward the pane bg.
      const lr = await list.evaluate((el) => {
        const r = el.getBoundingClientRect();
        return { left: r.left, bottom: r.bottom };
      });
      const stripClip = { x: Math.round(lr.left + 12), y: Math.round(lr.bottom - 30), width: 240, height: 28 };
      const fadedStrip = await page.screenshot({ clip: stripClip, animations: "disabled" });

      const probe = await list.evaluate((el) => {
        const r = el.getBoundingClientRect();
        const avatars = [...el.querySelectorAll(".avatar")].map((a) => a.getBoundingClientRect());
        const hit = avatars.find((a) => a.bottom > r.bottom - 34 && a.top < r.bottom - 2);
        if (!hit) return null;
        return { x: Math.round(hit.left + hit.width / 2), y: Math.round(Math.min(r.bottom - 3, hit.bottom - 4)) };
      });
      const fadedRgb = probe ? sample1x1Rgb(await page.screenshot({ clip: { x: probe.x, y: probe.y, width: 1, height: 1 }, animations: "disabled" })) : null;

      await page.evaluate(() => {
        const st = document.createElement("style");
        st.id = "pw-no-fade-probe";
        st.textContent = "[data-scroll-edge]::after { opacity: 0 !important; transition: none !important; }";
        document.head.appendChild(st);
      });
      const unfadedStrip = await page.screenshot({ clip: stripClip, animations: "disabled" });
      const unfadedRgb = probe ? sample1x1Rgb(await page.screenshot({ clip: { x: probe.x, y: probe.y, width: 1, height: 1 }, animations: "disabled" })) : null;
      await page.evaluate(() => document.getElementById("pw-no-fade-probe")?.remove());

      expect(fadedStrip.equals(unfadedStrip)).toBe(false);
      if (fadedRgb && unfadedRgb) {
        const diff =
          Math.abs(fadedRgb[0] - unfadedRgb[0]) +
          Math.abs(fadedRgb[1] - unfadedRgb[1]) +
          Math.abs(fadedRgb[2] - unfadedRgb[2]);
        expect(diff).toBeGreaterThan(20);
        if (theme.scheme === "light") {
          expect(fadedRgb[0] + fadedRgb[1] + fadedRgb[2]).toBeGreaterThan(unfadedRgb[0] + unfadedRgb[1] + unfadedRgb[2]);
        }
      }
    }
  });

  test("list fade in mid-scroll, ≥12px air and no fade at end, and rounded corner clearance in aire", async ({ page }) => {
    const aire = THEMES.find((t) => t.name === "aire")!;
    await page.setViewportSize({ width: 1280, height: 560 });
    await bootMindy(page, aire);
    await openSampleMessage(page);

    const list = page.locator(".pane .list");
    await expect(list).toHaveAttribute("data-scroll-edge", "");
    await expect(list).toHaveAttribute("data-overflow-end", "true");

    // Mid-scroll keeps the fade on.
    await list.evaluate((el) => { el.scrollTop = 120; el.dispatchEvent(new Event("scroll")); });
    await expect(list).toHaveAttribute("data-overflow-end", "true");

    // Scrolled to the end: no fade, last row fully visible with ≥12px breathing room below it.
    await list.evaluate((el) => { el.scrollTop = el.scrollHeight; el.dispatchEvent(new Event("scroll")); });
    await expect(list).toHaveAttribute("data-overflow-end", "false");

    const endMetrics = await page.evaluate(() => {
      const listEl = document.querySelector(".pane .list")!;
      const paneEl = document.querySelector(".pane")!;
      const rows = listEl.querySelectorAll('[role="row"]');
      const lastRow = rows[rows.length - 1];
      const listRect = listEl.getBoundingClientRect();
      const paneRect = paneEl.getBoundingClientRect();
      const lastRect = lastRow.getBoundingClientRect();
      const readerEl = document.querySelector(".reader")!;
      const readerScroll = document.querySelector(".reader .scroll")!;
      const radius = parseFloat(getComputedStyle(paneEl).borderBottomRightRadius);
      return {
        airBelowLastRow: listRect.bottom - lastRect.bottom,
        lastRowBottomWithinList: lastRect.bottom <= listRect.bottom + 0.5,
        listCornerClearance: paneRect.bottom - listRect.bottom,
        readerCornerClearance: readerEl.getBoundingClientRect().bottom - readerScroll.getBoundingClientRect().bottom,
        radius,
      };
    });
    expect(endMetrics.lastRowBottomWithinList).toBe(true);
    expect(endMetrics.airBelowLastRow).toBeGreaterThanOrEqual(12);
    expect(endMetrics.radius).toBeGreaterThanOrEqual(12);
    expect(endMetrics.listCornerClearance).toBeGreaterThanOrEqual(endMetrics.radius);
    expect(endMetrics.readerCornerClearance).toBeGreaterThanOrEqual(endMetrics.radius);
  });

  test("900x560, 1000x560, and 1100x560 fit all panes within the viewport with sidebar expanded and message open", async ({ page }) => {
    const aire = THEMES.find((t) => t.name === "aire")!;
    for (const width of [900, 1000, 1100]) {
      await page.setViewportSize({ width, height: 560 });
      await bootMindy(page, aire);
      await openSampleMessage(page);

      // Expand the sidebar from the rail.
      const toggleBtn = page.locator("nav.sidebar button.rail-btn").first();
      await toggleBtn.click();
      await expect(page.locator("nav.sidebar")).not.toHaveClass(/rail/);

      const rects = await page.evaluate(() => {
        const vw = window.innerWidth;
        const vh = window.innerHeight;
        const nav = document.querySelector("nav.sidebar")!.getBoundingClientRect();
        const pane = document.querySelector(".pane")!.getBoundingClientRect();
        const reader = document.querySelector(".reader")!.getBoundingClientRect();
        const controls = document.querySelector(".controls")?.getBoundingClientRect() ?? null;
        const toolbarButtons = [...document.querySelectorAll(".reader > .toolbar .tb")].map((b) => b.getBoundingClientRect());
        return { vw, vh, nav, pane, reader, controls, toolbarButtons };
      });

      for (const box of [rects.nav, rects.pane, rects.reader]) {
        expect(box.left).toBeGreaterThanOrEqual(0);
        expect(box.right).toBeLessThanOrEqual(rects.vw + 0.5);
        expect(box.bottom).toBeLessThanOrEqual(rects.vh + 0.5);
      }
      if (rects.controls) {
        for (const tb of rects.toolbarButtons) {
          expect(tb.right).toBeLessThanOrEqual(rects.controls.left + 1);
        }
      }
    }
  });

  test("AddAccountDialog standalone from Settings and Otra cuenta server settings at 900x560 and 1280x800 keep footer visible", async ({ page }) => {
    const aire = THEMES.find((t) => t.name === "aire")!;
    for (const vp of [{ width: 900, height: 560 }, { width: 1280, height: 800 }]) {
      await page.setViewportSize(vp);
      await bootMindy(page, aire);

      await page.getByRole("button", { name: "Settings" }).click();
      const settingsDialog = page.getByRole("dialog", { name: "Settings" });
      await settingsDialog.locator("#settings-tab-accounts").click();
      await settingsDialog.getByRole("button", { name: "Add account" }).click();

      // Standalone: Settings closed, only one dialog open.
      await expect(page.locator("dialog")).toHaveCount(1);
      const dialog = page.getByRole("dialog", { name: "Which email do you want to add?" });
      await expect(dialog).toBeVisible();

      await dialog.getByRole("button", { name: /Other account/i }).click();
      const otherDialog = page.getByRole("dialog", { name: "Other account" });
      await expect(otherDialog).toBeVisible();

      const emailInput = otherDialog.getByLabel("Email");
      await emailInput.fill("ada@fastmail.com");
      await expect(otherDialog.getByText("Settings automatically detected for fastmail.com")).toBeVisible();

      await otherDialog.locator("details.compact-details summary").last().click();
      await expect(otherDialog.locator("details.compact-details").last()).toHaveAttribute("open", "");

      const cancelBtn = otherDialog.getByRole("button", { name: "Cancel" });
      const addBtn = otherDialog.getByRole("button", { name: "Add account" });
      await expect(cancelBtn).toBeVisible();
      await expect(addBtn).toBeVisible();

      const bounds = await otherDialog.evaluate((el) => {
        const d = el.getBoundingClientRect();
        const footer = el.querySelector("footer")!.getBoundingClientRect();
        return { d, footer, vh: window.innerHeight };
      });
      expect(bounds.footer.bottom).toBeLessThanOrEqual(bounds.d.bottom + 0.5);
      expect(bounds.footer.bottom).toBeLessThanOrEqual(bounds.vh);

      await cancelBtn.click();
      await expect(page.getByRole("dialog", { name: "Settings" })).toBeVisible();
      await page.getByRole("dialog", { name: "Settings" }).getByRole("button", { name: "Close" }).click();
    }
  });

  test("AddAccountDialog step 1 to Gmail and disclosure at 900x560 and 1280x800 in en and es-419", async ({ page }) => {
    const aire = THEMES.find((t) => t.name === "aire")!;
    const cases = [
      {
        locale: "en" as const,
        settings: "Settings",
        addAccount: "Add account",
        step1Title: "Which email do you want to add?",
        gmailSub: "With your Google account",
        gmailTitle: "Connect Gmail",
        whyBtn: "Why?",
        hideBtn: "Hide",
        copyBtn: "Copy question for my AI",
        githubBtn: "View code on GitHub",
        continueBtn: "Continue with Google",
        cancelBtn: "Cancel",
      },
      {
        locale: "es-419" as const,
        settings: "Configuración",
        addAccount: "Agregar cuenta",
        step1Title: "¿Qué correo quieres agregar?",
        gmailSub: "Con tu cuenta de Google",
        gmailTitle: "Conectar Gmail",
        whyBtn: "¿Por qué?",
        hideBtn: "Ocultar",
        copyBtn: "Copiar pregunta para mi IA",
        githubBtn: "Ver el código en GitHub",
        continueBtn: "Continuar con Google",
        cancelBtn: "Cancelar",
      },
    ];

    for (const c of cases) {
      for (const vp of [{ width: 900, height: 560 }, { width: 1280, height: 800 }]) {
        await page.setViewportSize(vp);
        await bootMindy(page, aire, true, c.locale);

        await page.getByRole("button", { name: c.settings }).click();
        const settingsDialog = page.getByRole("dialog", { name: c.settings });
        await settingsDialog.locator("#settings-tab-accounts").click();
        await settingsDialog.getByRole("button", { name: c.addAccount }).click();

        const step1 = page.getByRole("dialog", { name: c.step1Title });
        await expect(step1).toBeVisible();
        await expect(step1.getByText(c.gmailSub)).toBeVisible();
        await step1.getByRole("button", { name: /Gmail/i }).click();

        const gmailDialog = page.getByRole("dialog", { name: c.gmailTitle });
        await expect(gmailDialog).toBeVisible();
        await expect(gmailDialog.getByRole("button", { name: c.continueBtn })).toBeVisible();

        const why = gmailDialog.getByRole("button", { name: c.whyBtn });
        await expect(why).toHaveAttribute("aria-expanded", "false");
        await why.click();
        await expect(gmailDialog.getByRole("button", { name: c.hideBtn })).toHaveAttribute("aria-expanded", "true");
        await expect(gmailDialog.getByRole("button", { name: c.copyBtn })).toBeVisible();
        await expect(gmailDialog.getByRole("button", { name: c.githubBtn })).toBeVisible();

        const bounds = await gmailDialog.evaluate((el) => {
          const d = el.getBoundingClientRect();
          const footer = el.querySelector("footer")!.getBoundingClientRect();
          return { d, footer, vh: window.innerHeight };
        });
        expect(bounds.footer.bottom).toBeLessThanOrEqual(bounds.d.bottom + 0.5);
        expect(bounds.footer.bottom).toBeLessThanOrEqual(bounds.vh);

        await gmailDialog.getByRole("button", { name: c.cancelBtn }).click();
        await expect(page.getByRole("dialog", { name: c.settings })).toBeVisible();
      }
    }
  });
});

test.describe("sidebar collapse and expand", () => {
  test("collapse to rail and expand back in light and aire at 1280x800 and 900x560", async ({ page }) => {
    for (const themeName of ["light", "aire"] as const) {
      const theme = THEMES.find((t) => t.name === themeName)!;

      // Wide viewport (1280x800): starts expanded, collapse -> rail, expand -> full sidebar.
      await page.setViewportSize({ width: 1280, height: 800 });
      await bootMindy(page, theme);
      const nav = page.locator("nav.sidebar");
      await expect(nav).not.toHaveClass(/rail/);

      const wideBefore = await page.evaluate(() => ({
        nav: document.querySelector("nav.sidebar")!.getBoundingClientRect().width,
        list: document.querySelector(".pane")!.getBoundingClientRect().width,
        reader: document.querySelector(".reader")!.getBoundingClientRect().width,
      }));

      await page.getByRole("button", { name: "Collapse sidebar" }).click();
      await expect(nav).toHaveClass(/rail/);
      await page.waitForFunction(() => document.querySelector("nav.sidebar")!.getBoundingClientRect().width <= 50);

      const wideCollapsed = await page.evaluate(() => ({
        nav: document.querySelector("nav.sidebar")!.getBoundingClientRect().width,
        list: document.querySelector(".pane")!.getBoundingClientRect().width,
        reader: document.querySelector(".reader")!.getBoundingClientRect().width,
      }));
      expect(wideCollapsed.nav).toBeLessThan(wideBefore.nav);
      expect(wideCollapsed.list + wideCollapsed.reader).toBeGreaterThan(wideBefore.list + wideBefore.reader);

      await page.getByRole("button", { name: "Expand sidebar" }).last().click();
      await expect(nav).not.toHaveClass(/rail/);

      // Narrow viewport (900x560): starts in rail, expand -> full sidebar, collapse -> rail with wider list.
      await page.setViewportSize({ width: 900, height: 560 });
      await bootMindy(page, theme);
      await expect(nav).toHaveClass(/rail/);

      await page.getByRole("button", { name: "Expand sidebar" }).last().click();
      await expect(nav).not.toHaveClass(/rail/);
      await page.waitForFunction(() => document.querySelector("nav.sidebar")!.getBoundingClientRect().width >= 180);

      const narrowExpandedList = await page.locator(".pane").evaluate((el) => el.getBoundingClientRect().width);
      await page.getByRole("button", { name: "Collapse sidebar" }).click();
      await expect(nav).toHaveClass(/rail/);
      await page.waitForFunction(() => document.querySelector("nav.sidebar")!.getBoundingClientRect().width <= 50);

      const narrowCollapsedList = await page.locator(".pane").evaluate((el) => el.getBoundingClientRect().width);
      expect(narrowCollapsedList).toBeGreaterThan(narrowExpandedList);
    }
  });

  test("Spanish sidebar expanded footer and collapsed rail screenshots", async ({ page }) => {
    test.skip(!process.env.MINDY_SIDEBAR_SHOT_DIR, "Only captures when MINDY_SIDEBAR_SHOT_DIR is set");
    const theme = THEMES.find((t) => t.name === "light")!;
    await page.setViewportSize({ width: 1280, height: 800 });
    await bootMindy(page, theme, true, "es-419");
    await expect(page.getByRole("button", { name: "Contraer panel" })).toBeVisible();
    await page.evaluate(() => document.fonts.ready);

    await page.screenshot({ path: `${process.env.MINDY_SIDEBAR_SHOT_DIR}/expanded-footer-es.png` });
    await page.getByRole("button", { name: "Contraer panel" }).click();
    await expect(page.locator("nav.sidebar")).toHaveClass(/rail/);
    await page.waitForFunction(() => document.querySelector("nav.sidebar")!.getBoundingClientRect().width <= 50);
    await page.screenshot({ path: `${process.env.MINDY_SIDEBAR_SHOT_DIR}/collapsed-rail-es.png` });
  });
});
