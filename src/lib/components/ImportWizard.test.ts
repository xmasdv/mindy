// @vitest-environment happy-dom
import { cleanup, render, screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "#lib/api";
import type { AddressBook, ImportPreview, ImportSummary, PreviewRow } from "#lib/ipc-types.generated";
import ImportWizard from "./ImportWizard.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const EMPTY_BOOK: AddressBook = { contacts: [], groups: [], frequency: {} };

function sampleRows(): PreviewRow[] {
  return [
    { index: 0, line: 2, status: "new", problem: null, name: "Lucía Fernández", email: "lucia@example.com", matches: null },
    { index: 1, line: 3, status: "duplicate", problem: null, name: "Ana García", email: "ana@acme.example", matches: "Ana García" },
    { index: 2, line: 4, status: "new", problem: "invalid_value", name: "Tomás Ibarra", email: null, matches: null },
    { index: 3, line: 5, status: "dropped", problem: "no_name", name: "", email: null, matches: null },
  ];
}

function sample(overrides: Partial<ImportPreview> = {}): ImportPreview {
  return {
    importId: "import-1",
    format: "google",
    total: 4,
    newCount: 2,
    duplicateCount: 1,
    problemCount: 2,
    rows: sampleRows(),
    rowsTruncated: false,
    ...overrides,
  };
}

const DONE: ImportSummary = { imported: 2, merged: 1, skipped: 0, failed: [{ line: 5, problem: "no_name" }], failedCount: 1, photosFailed: 0 };

beforeEach(() => {
  vi.spyOn(api, "loadAddressBook").mockResolvedValue(EMPTY_BOOK);
  vi.spyOn(api, "cancelImport").mockResolvedValue(null);
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

async function chooseSample(preview = sample()) {
  vi.spyOn(api, "startImport").mockResolvedValue(preview);
  const onclose = vi.fn();
  const user = userEvent.setup();
  render(ImportWizard, { props: { onclose } });
  await user.click(screen.getByRole("button", { name: "Choose file" }));
  await screen.findByText("New 2 · Duplicates 1 · Problems 2");
  return { user, onclose };
}

describe("the source step", () => {
  it("explains how to export from Google and Outlook, and offers the file dialog", () => {
    render(ImportWizard, { props: { onclose: vi.fn() } });
    expect(screen.getByText("Google Contacts")).toBeTruthy();
    expect(screen.getByText("Outlook")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Choose file" })).toBeTruthy();
    expect(screen.getByText(/Mindy reads the file on this computer/)).toBeTruthy();
  });

  it("a cancelled dialog keeps the source step and writes nothing", async () => {
    const start = vi.spyOn(api, "startImport").mockResolvedValue(null);
    const user = userEvent.setup();
    render(ImportWizard, { props: { onclose: vi.fn() } });
    await user.click(screen.getByRole("button", { name: "Choose file" }));
    expect(start).toHaveBeenCalledTimes(1);
    expect(screen.queryByText(/New \d+/)).toBeNull();
    expect(screen.getByRole("button", { name: "Choose file" })).toBeTruthy();
  });

  it("a file that is too large shows the reason in plain words", async () => {
    vi.spyOn(api, "startImport").mockRejectedValue({ kind: "too_large", message: "the file is over 20 MB" });
    const user = userEvent.setup();
    render(ImportWizard, { props: { onclose: vi.fn() } });
    await user.click(screen.getByRole("button", { name: "Choose file" }));
    expect((await screen.findByRole("alert")).textContent).toContain("Couldn't open the file");
  });

  it("an unknown format names the formats Mindy reads", async () => {
    vi.spyOn(api, "startImport").mockRejectedValue({ kind: "invalid", detail: "import_format", message: "unknown" });
    const user = userEvent.setup();
    render(ImportWizard, { props: { onclose: vi.fn() } });
    await user.click(screen.getByRole("button", { name: "Choose file" }));
    expect((await screen.findByRole("alert")).textContent).toContain("Google Contacts");
  });
});

describe("the preview step", () => {
  it("shows the counts, and a duplicate takes the default choice merge", async () => {
    await chooseSample();
    expect(screen.getByRole("button", { name: "Import 3" })).toBeTruthy();
    const duplicateRow = screen.getByText("Ana García").closest("li") as HTMLElement;
    expect(within(duplicateRow).getByRole("radio", { name: "Merge" }).getAttribute("aria-checked")).toBe("true");
  });

  it("changing the default to skip lowers what the import writes", async () => {
    const { user } = await chooseSample();
    const defaults = screen.getByRole("radiogroup", { name: "If the contact already exists" });
    await user.click(within(defaults).getByRole("radio", { name: "Skip" }));
    expect(screen.getByRole("button", { name: "Import 2" })).toBeTruthy();
  });

  it("a per-row choice changes that row only", async () => {
    const { user } = await chooseSample();
    const duplicateRow = screen.getByText("Ana García").closest("li") as HTMLElement;
    await user.click(within(duplicateRow).getByRole("radio", { name: "Add anyway" }));
    expect(screen.getByRole("button", { name: "Import 3" })).toBeTruthy();
    await user.click(within(duplicateRow).getByRole("radio", { name: "Skip" }));
    expect(screen.getByRole("button", { name: "Import 2" })).toBeTruthy();
  });

  it("the Problems chip shows only the rows with a problem, and says why", async () => {
    const { user } = await chooseSample();
    await user.click(screen.getByRole("button", { name: /Problems/ }));
    expect(screen.queryByText("Ana García")).toBeNull();
    expect(screen.getByText("No name or email: not imported")).toBeTruthy();
    expect(screen.getByText("An email address isn't valid: imported without it")).toBeTruthy();
  });

  it("a book with nothing to write disables the import button", async () => {
    vi.spyOn(api, "startImport").mockResolvedValue(sample({ newCount: 0, duplicateCount: 0, rows: [] }));
    const user = userEvent.setup();
    render(ImportWizard, { props: { onclose: vi.fn() } });
    await user.click(screen.getByRole("button", { name: "Choose file" }));
    const button = await screen.findByRole("button", { name: "Nothing to import" });
    expect((button as HTMLButtonElement).disabled).toBe(true);
  });
});

describe("commit and summary", () => {
  it("commits with the import id, the default and the changed rows, then shows the summary", async () => {
    const commit = vi.spyOn(api, "commitImport").mockResolvedValue(DONE);
    const { user } = await chooseSample();
    const duplicateRow = screen.getByText("Ana García").closest("li") as HTMLElement;
    await user.click(within(duplicateRow).getByRole("radio", { name: "Skip" }));
    await user.click(screen.getByRole("button", { name: "Import 2" }));
    expect(commit).toHaveBeenCalledWith("import-1", "merge", [{ index: 1, action: "skip" }]);
    const added = await screen.findByText("Added");
    expect(added.previousElementSibling?.textContent).toBe("2");
    expect(screen.getByText("Merged").previousElementSibling?.textContent).toBe("1");
    expect(screen.getByText("Not imported").previousElementSibling?.textContent).toBe("1");
    expect(screen.getByText("Rows that were not imported")).toBeTruthy();
  });

  it("a failed commit keeps the preview so the user can retry", async () => {
    vi.spyOn(api, "commitImport").mockRejectedValue({ kind: "storage", message: "disk full" });
    const { user } = await chooseSample();
    await user.click(screen.getByRole("button", { name: "Import 3" }));
    expect((await screen.findByRole("alert")).textContent).toContain("Couldn't import");
    expect(screen.getByRole("button", { name: "Import 3" })).toBeTruthy();
  });

  it("view contacts closes the wizard", async () => {
    vi.spyOn(api, "commitImport").mockResolvedValue(DONE);
    const { user, onclose } = await chooseSample();
    await user.click(screen.getByRole("button", { name: "Import 3" }));
    await user.click(await screen.findByRole("button", { name: "View contacts" }));
    expect(onclose).toHaveBeenCalledTimes(1);
  });
});

describe("cancel", () => {
  it("cancel on the preview drops the open import and closes the wizard", async () => {
    const { user, onclose } = await chooseSample();
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(api.cancelImport).toHaveBeenCalledWith("import-1");
    expect(onclose).toHaveBeenCalledTimes(1);
  });

  it("back returns to the source step and drops the preview", async () => {
    const { user } = await chooseSample();
    await user.click(screen.getByRole("button", { name: "Back" }));
    expect(api.cancelImport).toHaveBeenCalledWith("import-1");
    expect(screen.getByRole("button", { name: "Choose file" })).toBeTruthy();
  });

  it("Escape cancels the open import", async () => {
    const { user, onclose } = await chooseSample();
    screen.getByRole("button", { name: "Cancel" }).focus();
    await user.keyboard("{Escape}");
    expect(api.cancelImport).toHaveBeenCalledWith("import-1");
    expect(onclose).toHaveBeenCalled();
  });
});
