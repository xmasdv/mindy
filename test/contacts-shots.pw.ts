// Owner screenshots for the contacts screens (#229-3). NOT part of the CI visual suite: it runs only with
// SHOTS=1, so `npm run test:visual` skips it. Boots Mindy in browser mode with the mock address book, seeds
// realistic contacts through the same preview commands the app uses, and writes PNGs to /tmp/mindy-shots/.
//   SHOTS=1 npx playwright test test/contacts-shots.pw.ts
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { expect, test, type Page } from "@playwright/test";
import { en } from "../src/lib/i18n/en";
import { es } from "../src/lib/i18n/es";

const OUT_DIR = "/tmp/mindy-shots";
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

interface Person {
  name: string;
  email: string;
  org?: string;
  title?: string;
  phone?: string;
  notes?: string;
  /** Hue of a generated avatar photo; absent for initials only. */
  photoHue?: number;
}

const PEOPLE: Person[] = [
  { name: "Ana García", email: "ana.garcia@acme.example", org: "ACME S.A.", title: "Gerente de compras", phone: "+54 11 4555-0101", photoHue: 12, notes: "Prefiere reuniones por la mañana." },
  { name: "Susana Ruiz", email: "susana.ruiz@mail.example", phone: "+54 9 351 555-0144" },
  { name: "Núñez Pablo", email: "pablo.nunez@estudio.example", org: "Estudio Núñez", title: "Abogado" },
  { name: "Grace Hopper", email: "grace@navy.example", org: "US Navy", title: "Rear Admiral", photoHue: 210 },
  { name: "Daniel Okafor", email: "daniel.okafor@northwind.example", org: "Northwind Traders" },
  { name: "Lucía Fernández", email: "lucia.fernandez@gmail.example", phone: "+34 612 345 678", photoHue: 300 },
  { name: "Mateo Ferrer", email: "mateo@ferrer.example" },
  { name: "Emma Johnson", email: "emma.johnson@outlook.example", org: "Fabrikam", title: "Product lead" },
  { name: "Ana Laura Pérez", email: "analaura.perez@example.org", phone: "+54 11 5555-0198" },
  { name: "Julián Ibarra", email: "julian@ibarra.example", org: "Ibarra & Asociados" },
  { name: "Hannah Müller", email: "hannah.mueller@example.de", org: "Müller GmbH", photoHue: 160 },
  { name: "Tomás Gil", email: "tomas.gil@example.com", phone: "+598 99 123 456" },
];

const GROUPS: { name: string; members: number[] }[] = [
  { name: "Trabajo", members: [0, 3, 4, 9] },
  { name: "Club de lectura", members: [1, 5, 8] },
];

/** Boots Mindy in browser mode with the mock backend, as test/visual.pw.ts does (copied, not imported). */
async function boot(page: Page, scheme: Scheme): Promise<void> {
  await page.clock.setFixedTime(FIXED_NOW);
  await page.emulateMedia({ colorScheme: scheme });
  await page.addInitScript(([selected, locale]: [Scheme, string]) => {
    localStorage.clear();
    localStorage.setItem("mindy.ui.theme", selected);
    localStorage.setItem("mindy.ui.locale", locale);
    const mockPath = "/src/lib/mock.ts";
    const mockPromise = import(mockPath) as Promise<{ mockInvoke: (cmd: string, args: Record<string, unknown>) => Promise<unknown> }>;
    let callbackId = 1;
    const internals = {
      metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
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
            return locale;
          default: {
            const { mockInvoke } = await mockPromise;
            return await mockInvoke(cmd, args);
          }
        }
      },
    };
    Object.defineProperty(window, "__TAURI_INTERNALS__", { value: internals, configurable: true });
    Object.defineProperty(window, "__TAURI_EVENT_PLUGIN_INTERNALS__", { value: { unregisterListener: () => {} }, configurable: true });
  }, [scheme, APP_LOCALE] as [Scheme, string]);

  await page.goto("/");
  await expect(page.locator("html")).toHaveAttribute("data-theme", scheme);
  await expect(page.getByText("Quarterly planning notes").first()).toBeVisible();
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
  await page.evaluate(() => document.fonts.ready);
}

/** Seeds the address book through the same commands the app calls (save_contact, save_group). */
async function seed(page: Page): Promise<void> {
  await page.evaluate(
    async ({ people, groups }: { people: Person[]; groups: { name: string; members: number[] }[] }) => {
      type Invoke = (cmd: string, args: Record<string, unknown>) => Promise<unknown>;
      const invoke = (window as unknown as { __TAURI_INTERNALS__: { invoke: Invoke } }).__TAURI_INTERNALS__.invoke;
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
      const ids: string[] = [];
      for (const person of people) {
        const contact = {
          id: "", uid: "", displayName: person.name, given: null, family: null,
          emails: [{ label: "work", value: person.email }],
          phones: person.phone ? [{ label: "mobile", value: person.phone }] : [],
          org: person.org ?? null, title: person.title ?? null, notes: person.notes ?? null,
          hasPhoto: false, groups: [], source: { kind: "local" }, etag: null, readOnly: false, updated: new Date().toISOString(),
        };
        const photo = person.photoHue === undefined ? null : { kind: "upload", dataBase64: avatar(person.photoHue) };
        const saved = (await invoke("save_contact", { contact, photo })) as { id: string };
        ids.push(saved.id);
      }
      for (const group of groups) {
        await invoke("save_group", { group: { id: "", name: group.name, members: group.members.map((i) => ids[i]) } });
      }
    },
    { people: PEOPLE, groups: GROUPS },
  );
}

test.describe("contacts screenshots for the owner", () => {
  test.skip(!process.env.SHOTS, "owner screenshots: run with SHOTS=1");

  for (const scheme of ["light", "dark"] as const) {
    test(`contacts screens (${LOCALE}, ${scheme})`, async ({ page }) => {
      test.setTimeout(180_000);
      const dir = join(OUT_DIR, LOCALE);
      mkdirSync(dir, { recursive: true });
      const shot = (name: string) => page.screenshot({ path: join(dir, `${name}-${scheme}.png`) });

      await boot(page, scheme);
      await seed(page);

      // Settings > Contacts: the list with the search field on top.
      await page.getByRole("button", { name: L("sidebar.settings") }).click();
      await page.locator("#settings-tab-contacts").click();
      const search = page.getByRole("combobox", { name: L("contacts.search") });
      await expect(page.getByRole("option", { name: /Ana García/ })).toBeVisible();
      await shot("01-contacts-list");

      // Typing "ana" filters at once; the field keeps focus.
      await search.click();
      await search.pressSequentially("ana", { delay: 40 });
      await expect(page.getByRole("option")).toHaveCount(3);
      await shot("02-search-typing");

      // Card of Ana García (from the list).
      await search.fill("");
      await page.getByRole("option", { name: /Ana García/ }).click();
      const card = page.getByRole("dialog", { name: "Ana García" });
      await expect(card).toBeVisible();
      await shot("03-contact-card");

      // Editor, opened from the card, scrolled to its end so the groups show above the footer.
      await card.getByRole("button", { name: L("contacts.card.edit") }).click();
      const editor = page.getByRole("dialog", { name: L("contacts.editor.editTitle") });
      await expect(editor).toBeVisible();
      await editor.locator(".body").evaluate((el) => {
        el.scrollTop = el.scrollHeight;
      });
      await expect(editor.getByRole("button", { name: L("contacts.editor.createGroup") })).toBeInViewport();
      await shot("04-editor");
      await editor.getByRole("button", { name: L("common.cancel") }).click();
      await expect(editor).toHaveCount(0);
      await page.keyboard.press("Escape");

      // Recipient suggestions: the reader's sender card -> Write -> To field, typed "ana".
      await expect(page.getByRole("dialog", { name: L("sidebar.settings") })).toHaveCount(0);
      await page.getByText("Quarterly planning notes").first().click();
      await page.locator(".reader .from-name").click();
      await page.getByRole("dialog").getByRole("button", { name: L("contacts.card.write") }).click();
      const to = page.getByRole("combobox", { name: L("compose.forward.to") });
      await to.click();
      await to.fill("");
      await to.pressSequentially("ana", { delay: 40 });
      await expect(page.getByRole("listbox")).toBeVisible();
      await shot("05-recipient-suggestions");
    });
  }
});
