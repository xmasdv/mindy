import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { mail } from "./store.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

describe("mail.openAttachment", () => {
  beforeEach(() => vi.restoreAllMocks());
  it("does nothing without an open location", async () => {
    const spy = vi.spyOn(api, "openAttachment").mockResolvedValue(null);
    await mail.openAttachment(1, 0, 10);
    expect(spy).not.toHaveBeenCalled();
  });
});
