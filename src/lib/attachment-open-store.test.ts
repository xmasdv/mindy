import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { ref, typedError } from "./test-support";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

describe("mail.openAttachment / saveAttachment", () => {
  beforeEach(() => vi.restoreAllMocks());

  it("opens the attachment of exactly the ref it is given (the open message's)", async () => {
    const spy = vi.spyOn(api, "openAttachment").mockResolvedValue(null);
    await mail.openAttachment(ref("a", "INBOX", 7, 5), 2, 10);
    expect(spy).toHaveBeenCalledExactlyOnceWith(ref("a", "INBOX", 7, 5), 2);
  });

  it("saves by ref and reports a typed failure with the mapped message", async () => {
    vi.spyOn(api, "saveAttachment").mockRejectedValue(typedError("blocked_attachment"));
    const error = vi.spyOn(toasts, "error").mockImplementation(() => 0);
    await mail.saveAttachment(ref("a", "INBOX", 7, 5), 0);
    expect(error).toHaveBeenCalledWith("Could not save attachment: This attachment was blocked for your safety.");
  });
});
