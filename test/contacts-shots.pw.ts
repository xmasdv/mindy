// Owner screenshots for the contacts screens (#229-3, 2.0 redesign). NOT part of the CI visual suite: it runs
// only with SHOTS=1, so `npm run test:visual` skips it. Boots Mindy in browser mode with the mock address book,
// seeds realistic contacts through the same preview commands the app calls, and writes PNGs to
// /tmp/mindy-shots4/<locale>/ (light and dark), design round 2. Run once per language:
//   SHOTS=1 SHOTS_LANG=es npx playwright test test/contacts-shots.pw.ts
//   SHOTS=1 SHOTS_LANG=en npx playwright test test/contacts-shots.pw.ts
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { expect, test, type Page } from "@playwright/test";
import { en } from "../src/lib/i18n/en";
import { es } from "../src/lib/i18n/es";

const OUT_DIR = "/tmp/mindy-shots4";
const IMPORT_OUT_DIR = "/tmp/mindy-shots5";
const LOCALE = process.env.SHOTS_LANG === "es" ? "es" : "en";
/** The app's own locale values (en, es-419), and the catalogue the labels are read from. */
const APP_LOCALE = LOCALE === "es" ? "es-419" : "en";
const CATALOGUE: Record<string, unknown> = LOCALE === "es" ? es : en;

/** A label from the catalogue, so the test finds the same text the app shows in this locale. */
function L(key: string, params: Record<string, string> = {}): string {
  const entry = CATALOGUE[key];
  const text = typeof entry === "string" ? entry : (entry as { other: string }).other;
  return text.replace(/\{(\w+)\}/g, (_, name: string) => params[name] ?? `{${name}}`);
}
const FIXED_NOW = new Date("2026-06-15T14:00:00Z");

type Scheme = "light" | "dark";

interface Phone {
  label: string;
  value: string;
}

interface Person {
  name: string;
  /** The principal address. */
  email: string;
  /** Every address, principal first, when the person has more than one. */
  emails?: { label: string; value: string }[];
  org?: string;
  title?: string;
  phone?: string;
  notes?: string;
  /** Hue of a generated avatar photo; absent for initials only. */
  photoHue?: number;
  nickname?: string;
  department?: string;
  birthday?: string;
  phones?: Phone[];
  address?: { label: string; street: string; city: string; postalCode: string; country: string };
  websites?: { label: string; value: string }[];
  handles?: { label: string; value: string }[];
}

const PEOPLE: Person[] = [
  { name: "Ana García", email: "ana.garcia@acme.example", org: "ACME S.A.", title: "Gerente de compras", phone: "+54 11 4555-0101", photoHue: 12, notes: "Prefiere reuniones por la mañana." },
  { name: "Susana Ruiz", email: "susana.ruiz@mail.example", phone: "+54 9 351 555-0144" },
  { name: "Núñez Pablo", email: "pablo.nunez@estudio.example", org: "Estudio Núñez", title: "Abogado" },
  { name: "Grace Hopper", email: "grace@navy.example", org: "US Navy", title: "Rear Admiral", photoHue: 210, phones: [{ label: "mobile", value: "+54 9 11 5555-0123" }] },
  { name: "Daniel Okafor", email: "daniel.okafor@northwind.example", org: "Northwind Traders" },
  { name: "Lucía Fernández", email: "lucia.fernandez@gmail.example", phone: "+34 612 345 678", photoHue: 300 },
  { name: "Mateo Ferrer", email: "mateo@ferrer.example" },
  { name: "Emma Johnson", email: "emma.johnson@outlook.example", org: "Fabrikam", title: "Product lead" },
  { name: "Ana Laura Pérez", email: "analaura.perez@example.org", phone: "+54 11 5555-0198" },
  { name: "Julián Ibarra", email: "julian@ibarra.example", org: "Ibarra & Asociados" },
  { name: "Hannah Müller", email: "hannah.mueller@example.de", org: "Müller GmbH", photoHue: 160 },
  { name: "Tomás Gil", email: "tomas.gil@example.com", phone: "+598 99 123 456" },
  {
    name: "Carlos Méndez",
    email: "carlos.mendez@acme.example",
    // Ten addresses (the owner's case): the list shows the principal one and "+9"; Write has the ▾ for the rest.
    emails: [
      { label: "work", value: "carlos.mendez@acme.example" },
      { label: "home", value: "carlos.mendez@gmail.example" },
      { label: "other", value: "cmendez1984@hotmail.example" },
      { label: "work", value: "carlos.m@proveedor.example" },
      { label: "work", value: "compras@acme.example" },
      { label: "work", value: "carlos.mendez@acme-club.example" },
      { label: "home", value: "charly.mendez@example.net" },
      { label: "other", value: "carlos@mendez.example" },
      { label: "other", value: "cm.compras@example.org" },
      { label: "home", value: "mendez.carlos@example.com" },
    ],
    org: "ACME S.A.",
    title: "Analista de compras",
    department: "Compras",
    nickname: "Charly",
    birthday: "1984-03-09",
    phones: [
      { label: "mobile", value: "011 15 4444-0199" },
      { label: "work", value: "11 4444-0100" },
    ],
    address: { label: "work", street: "Av. Corrientes 1234, piso 5", city: "Buenos Aires", postalCode: "C1043", country: "Argentina" },
    websites: [{ label: "work", value: "https://acme.example" }],
    handles: [{ label: "teams", value: "carlos.mendez@acme.example" }],
  },
];

const GROUPS: { name: string; members: number[] }[] = [
  { name: "Trabajo", members: [0, 3, 4, 9, 12] },
  { name: "Club de lectura", members: [1, 5, 8] },
];

/** A group to seed, by index into PEOPLE. */
interface GroupSeed {
  name: string;
  members: number[];
}

interface BootData {
  scheme: Scheme;
  locale: string;
  people: Person[];
  groups: GroupSeed[];
}

/**
 * Boots Mindy in browser mode with the mock backend (as test/visual.pw.ts does), and seeds the address book
 * before the app's first read: every invoke waits for the seeding, so the window and the search see the
 * contacts from the start. The seeding goes through the same commands the app calls (save_contact, save_group).
 */
async function boot(page: Page, scheme: Scheme, path: string, people: Person[] = PEOPLE): Promise<void> {
  await page.clock.setFixedTime(FIXED_NOW);
  await page.emulateMedia({ colorScheme: scheme });
  await page.addInitScript(
    (data: BootData) => {
      localStorage.clear();
      localStorage.setItem("mindy.ui.theme", data.scheme);
      localStorage.setItem("mindy.ui.locale", data.locale);
      type Invoke = (cmd: string, args: Record<string, unknown>) => Promise<unknown>;
      const avatar = (hue: number): string => {
        const canvas = document.createElement("canvas");
        canvas.width = 128;
        canvas.height = 128;
        const ctx = canvas.getContext("2d");
        if (!ctx) throw new Error("no 2d canvas");
        const fill = ctx.createLinearGradient(0, 0, 128, 128);
        fill.addColorStop(0, `hsl(${hue} 55% 58%)`);
        fill.addColorStop(1, `hsl(${hue + 40} 55% 34%)`);
        ctx.fillStyle = fill;
        ctx.fillRect(0, 0, 128, 128);
        ctx.fillStyle = "rgba(255,255,255,0.9)";
        ctx.beginPath();
        ctx.arc(64, 50, 22, 0, Math.PI * 2);
        ctx.fill();
        ctx.beginPath();
        ctx.ellipse(64, 124, 40, 32, 0, Math.PI, 0);
        ctx.fill();
        return canvas.toDataURL("image/png").split(",")[1];
      };
      const mockPath = "/src/lib/mock.ts";
      const mockPromise = import(mockPath) as Promise<{ mockInvoke: Invoke }>;
      const seeding = mockPromise.then(async ({ mockInvoke }) => {
        const ids: string[] = [];
        for (const person of data.people) {
          const contact = {
            id: "", uid: "", displayName: person.name, given: null, family: null,
            emails: person.emails ?? [{ label: "work", value: person.email }],
            phones: person.phones ?? (person.phone ? [{ label: "mobile", value: person.phone }] : []),
            org: person.org ?? null, title: person.title ?? null, notes: person.notes ?? null,
            nickname: person.nickname, department: person.department, birthday: person.birthday,
            addresses: person.address ? [{ ...person.address }] : [],
            websites: person.websites ?? [], handles: person.handles ?? [], related: [],
            hasPhoto: false, groups: [], source: { kind: "local" }, etag: null, readOnly: false, favorite: false, updated: new Date().toISOString(),
          };
          const photo = person.photoHue === undefined ? null : { kind: "upload", dataBase64: avatar(person.photoHue) };
          const saved = (await mockInvoke("save_contact", { contact, photo })) as { id: string };
          ids.push(saved.id);
        }
        for (const group of data.groups) {
          await mockInvoke("save_group", { group: { id: "", name: group.name, members: group.members.map((i) => ids[i]) } });
        }
      });
      const internals = {
        metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
        transformCallback: (() => {
          let callbackId = 1;
          return () => callbackId++;
        })(),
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
              return 1;
            case "plugin:event|unlisten":
              return null;
            case "plugin:app|version":
              return "1.0.0";
            case "updater_configured":
              return false;
            case "read_language":
              return data.locale;
            default: {
              await seeding;
              const { mockInvoke } = await mockPromise;
              return await mockInvoke(cmd, args);
            }
          }
        },
      };
      Object.defineProperty(window, "__TAURI_INTERNALS__", { value: internals, configurable: true });
      Object.defineProperty(window, "__TAURI_EVENT_PLUGIN_INTERNALS__", { value: { unregisterListener: () => {} }, configurable: true });
    },
    { scheme, locale: APP_LOCALE, people, groups: people === PEOPLE ? GROUPS : [] } as BootData,
  );

  await page.goto(path);
  await expect(page.locator("html")).toHaveAttribute("data-theme", scheme);
  if (path === "/") await expect(page.getByText("Quarterly planning notes").first()).toBeVisible();
  else await expect(page.getByRole("combobox", { name: L("contacts.search") })).toBeVisible();
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
  await page.evaluate(() => document.fonts.ready);
}

test.describe("contacts design round 1 screenshots", () => {
  test.skip(!process.env.SHOTS, "owner screenshots: run with SHOTS=1");

  for (const scheme of ["light", "dark"] as const) {
    test(`contacts design round 1 (${LOCALE}, ${scheme})`, async ({ page, context }) => {
      test.setTimeout(300_000);
      const dir = join(OUT_DIR, LOCALE);
      mkdirSync(dir, { recursive: true });
      const shot = (target: Page, name: string) => target.screenshot({ path: join(dir, `${name}-${scheme}.png`) });

      // 01: the main window, the contacts button next to Compose.
      await boot(page, scheme, "/");
      await expect(page.getByRole("button", { name: L("contacts.window.open") }).first()).toBeVisible();
      await shot(page, "01-main-with-contacts-button");

      // 06: the floating card anchored to the reader's sender. No backdrop, Escape closes it.
      await page.getByText("Quarterly planning notes").first().click();
      await page.locator(".reader .from-name").click();
      const card = page.getByRole("dialog", { name: "Grace Hopper" });
      await expect(card).toBeVisible();
      await expect(page.locator("dialog[open]")).toHaveCount(0);
      await shot(page, "06-floating-card-anchored");
      await page.keyboard.press("Escape");
      await expect(card).toHaveCount(0);

      // 07: the unified search for "grace": contacts first, the first contact highlighted by the arrow key.
      const searchBox = page.locator(".searchbox input");
      await searchBox.click();
      await searchBox.pressSequentially("grace", { delay: 30 });
      await expect(page.getByRole("group", { name: L("search.contacts") })).toBeVisible();
      await searchBox.press("ArrowDown");
      await expect(page.locator(".suggest .hit.active")).toHaveCount(1);
      await shot(page, "07-unified-search");
      await searchBox.fill("");
      await searchBox.press("Escape");

      // 09: Settings > Composing, where the default phone country now lives.
      await page.getByRole("button", { name: L("sidebar.settings") }).first().click();
      await page.getByText(L("settings.cat.composing"), { exact: true }).first().click();
      await expect(page.getByText("ada-work@example.test")).toBeVisible();
      const country = page.getByText(L("contacts.country.section"), { exact: true });
      await country.scrollIntoViewIfNeeded();
      await expect(country).toBeVisible();
      await shot(page, "09-settings-country");
      await page.keyboard.press("Escape");

      // 02 to 05: the contacts window. Carlos Méndez is a favourite, with recent mail from the cache.
      const win = await context.newPage();
      await boot(win, scheme, "/contacts");
      await win.getByRole("option", { name: /Carlos Méndez/ }).click();
      await expect(win.getByRole("heading", { level: 2, name: "Carlos Méndez" })).toBeVisible();
      await win.locator(".detail-pane").getByRole("button", { name: L("contacts.favorite.add") }).click();
      await expect(win.getByRole("button", { name: L("contacts.favorite.remove") })).toBeVisible();
      await expect(win.getByRole("button", { name: /Cierre del trimestre|Quarter/ }).first()).toBeVisible();
      await shot(win, "02-window-list-and-detail");
      // 02b: the same person scrolled to "Recent emails", the cached mail from them (below the fold in 02).
      await win.locator("article.detail").evaluate((el) => {
        el.scrollTop = el.scrollHeight;
      });
      await expect(win.getByRole("button", { name: /Cierre del trimestre|Quarter/ }).first()).toBeVisible();
      await shot(win, "02b-window-recent-mail");
      await win.locator("article.detail").evaluate((el) => {
        el.scrollTop = 0;
      });
      // 11: ten addresses. The ▾ next to Write lists them all; Write itself uses the principal one.
      await win.getByRole("button", { name: L("contacts.card.writeTo.choose") }).click();
      await expect(win.getByRole("menu")).toBeVisible();
      await shot(win, "11-many-emails-write-menu");
      await win.keyboard.press("Escape");
      await expect(win.getByRole("menu")).toHaveCount(0);

      // 03: the video menu with Teams chat, Teams call and Meet.
      await win.locator(".detail-pane").getByRole("button", { name: L("contacts.action.video") }).click();
      await expect(win.getByRole("menu", { name: L("contacts.action.video") })).toBeVisible();
      await shot(win, "03-window-videollamada-menu-open");
      await win.getByRole("heading", { level: 2, name: "Carlos Méndez" }).click();

      // 04: edit in place. The pane becomes the form; Save and Cancel stay at its bottom.
      await win.locator(".detail-pane").getByRole("button", { name: L("contacts.action.more") }).click();
      await win.getByRole("menuitem", { name: L("contacts.card.edit") }).click();
      await expect(win.locator(".detail-pane form.editor.inline")).toBeVisible();
      await shot(win, "04-window-edit-in-place");
      await win.locator(".detail-pane").getByRole("button", { name: L("common.cancel") }).click();
      await expect(win.locator(".detail-pane form.editor.inline")).toHaveCount(0);

      // 10: unsaved changes. Edit, change the name, pick another person: the form asks before it is left.
      await win.locator(".detail-pane").getByRole("button", { name: L("contacts.action.more") }).click();
      await win.getByRole("menuitem", { name: L("contacts.card.edit") }).click();
      await win.locator(".detail-pane").getByLabel(L("contacts.editor.name"), { exact: true }).fill("Carlos Méndez (borrador)");
      await win.getByRole("option", { name: /Susana Ruiz/ }).click();
      const ask = win.getByRole("alertdialog", { name: L("contacts.unsaved.title") });
      await expect(ask).toBeVisible();
      await shot(win, "10-unsaved-changes-dialog");
      await ask.getByRole("button", { name: L("contacts.unsaved.discard") }).click();
      await expect(ask).toHaveCount(0);

      // 05: the search for "car": every match highlighted in the list.
      const search = win.getByRole("combobox", { name: L("contacts.search") });
      await search.fill("car");
      await expect(win.locator(".list mark").first()).toBeVisible();
      await shot(win, "05-window-search-highlight");
      await search.fill("");

      // 08: the empty book, with its one action.
      const empty = await context.newPage();
      await boot(empty, scheme, "/contacts", []);
      await expect(empty.getByText(L("contacts.empty.title"))).toBeVisible();
      await shot(empty, "08-empty-state");
      await empty.close();
      await win.close();
    });
  }
});

// Import wizard (2.0 #230-3a): the three steps, in the contacts window, light and dark. Writes to
// /tmp/mindy-shots5/<locale>/ as 12-import-step1, 13-import-preview and 14-import-summary.
test.describe("contacts import wizard screenshots", () => {
  test.skip(!process.env.SHOTS, "owner screenshots: run with SHOTS=1");

  for (const scheme of ["light", "dark"] as const) {
    test(`contacts import wizard (${LOCALE}, ${scheme})`, async ({ page }) => {
      test.setTimeout(180_000);
      const dir = join(IMPORT_OUT_DIR, LOCALE);
      mkdirSync(dir, { recursive: true });
      const shot = (name: string) => page.screenshot({ path: join(dir, `${name}-${scheme}.png`) });

      // 12: the first step, with the two export guides and the one button.
      await boot(page, scheme, "/contacts");
      await page.locator(".contacts .toolbar").getByRole("button", { name: L("contacts.action.more") }).click();
      await page.getByRole("menuitem", { name: L("contacts.import.menu") }).click();
      await expect(page.getByRole("heading", { level: 2, name: L("contacts.import.title") })).toBeVisible();
      await shot("12-import-step1");

      // 13: the preview of the sample export: three new rows, two duplicates of seeded contacts, two problems.
      await page.getByRole("button", { name: L("contacts.import.chooseFile") }).click();
      await expect(page.getByText(L("contacts.import.counts", { new: "3", duplicates: "2", problems: "2" }))).toBeVisible();
      await expect(page.getByRole("radiogroup", { name: L("contacts.import.duplicates.label") })).toBeVisible();
      await shot("13-import-preview");

      // 14: the summary after the import of five contacts (three new and two merged).
      await page.getByRole("button", { name: L("contacts.import.importCount", { count: "5" }) }).click();
      await expect(page.getByText(L("contacts.import.summary.title"))).toBeVisible();
      await shot("14-import-summary");
    });
  }
});
