import { describe, expect, it, vi } from "vitest";
import type { Folder, FolderRole } from "./types";

const locale = vi.hoisted(() => ({ value: "en" as "en" | "es-419" }));
vi.mock("#lib/locale.svelte", () => ({
  currentLocale: () => locale.value,
  tr: (en: string, es: string) => locale.value === "en" ? en : es,
}));

import { buildFolderTree, folderLabel, formatFullDate, formatListDate } from "./format";

const folder = (path: string, role: FolderRole | null, name = path): Folder => ({
  path, name, role, delimiter: "/", selectable: true,
});

describe("localized folder and date displays", () => {
  it("localizes known roles without changing folder keys or custom names", () => {
    const roles: [FolderRole, string, string][] = [
      ["inbox", "Inbox", "Bandeja de entrada"],
      ["drafts", "Drafts", "Borradores"],
      ["sent", "Sent", "Enviados"],
      ["archive", "Archive", "Archivo"],
      ["all", "All mail", "Todos los correos"],
      ["junk", "Spam", "Correo no deseado"],
      ["trash", "Trash", "Papelera"],
    ];
    for (const [role, en, es] of roles) {
      const f = folder(`server/${role}`, role, "Server name");
      locale.value = "en";
      expect(folderLabel(f)).toBe(en);
      locale.value = "es-419";
      expect(folderLabel(f)).toBe(es);
      expect(buildFolderTree([f])[0].children[0].key).toBe(f.path);
    }
    for (const language of ["en", "es-419"] as const) {
      locale.value = language;
      expect(folderLabel(folder("inbox", null))).toBe(language === "en" ? "Inbox" : "Bandeja de entrada");
      expect(folderLabel(folder("Projects/Sent", null, "Sent"))).toBe("Sent");
      expect(folderLabel(folder("Projects/Custom", "unknown" as FolderRole, "Personal"))).toBe("Personal");
      expect(folderLabel(folder("Projects/Custom", null, ""))).toBe("Projects/Custom");
    }
  });

  it("formats today, yesterday, older dates and full dates in the current locale", () => {
    const now = new Date(2025, 5, 15, 15, 30);
    const yesterday = new Date(2025, 5, 14, 12);
    const older = new Date(2025, 5, 1, 12);
    const previousYear = new Date(2024, 5, 1, 12);
    for (const language of ["en", "es-419"] as const) {
      locale.value = language;
      expect(formatListDate(now.toISOString(), now)).toBe(now.toLocaleTimeString(language, { hour: "numeric", minute: "2-digit" }));
      expect(formatListDate(yesterday.toISOString(), now)).toBe(language === "en" ? "Yesterday" : "Ayer");
      expect(formatListDate(older.toISOString(), now)).toBe(older.toLocaleDateString(language, { month: "short", day: "numeric" }));
      expect(formatListDate(previousYear.toISOString(), now)).toBe(previousYear.toLocaleDateString(language, { year: "numeric", month: "short", day: "numeric" }));
      expect(formatFullDate(older.toISOString())).toBe(older.toLocaleString(language, { dateStyle: "medium", timeStyle: "short" }));
      expect(formatListDate(null, now)).toBe("");
      expect(formatFullDate("invalid")).toBe("");
    }
  });
});
