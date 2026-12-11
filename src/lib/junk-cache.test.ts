import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { mail } from "./store.svelte";
import type { MessageDetail } from "./types";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const detail = (remoteImages: "shown" | "blocked", html: string) =>
  ({ uid: 1, folder: "Spam", subject: "s", from: [], to: [], cc: [], replyTo: [], date: null, messageId: null, references: [], html, text: "", attachments: [], remoteImages }) as unknown as MessageDetail;

const IMG = '<img src="https://img.example/p.png">';
const folders = (role: string | null) => [{ path: "Spam", name: "Spam", delimiter: "/", role, selectable: true }];

describe("cached bodies and Junk", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    mail.unified = true;
    mail.current = null;
    mail.messages = [{ accountId: "a", folder: "Spam", uid: 1, rowId: 101, subject: "s", from: [], to: [], date: null, seen: true, flagged: false, answered: false, size: 0, uidValidity: 7 }] as never;
    mail.openUid = null;
    mail.detail = null;
    mail.folders = { a: folders(null) };
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
    (mail as unknown as { detailCache: Map<string, MessageDetail> }).detailCache.clear();
  });

  const cache = () => (mail as unknown as { detailCache: Map<string, MessageDetail> }).detailCache;

  it("an image-enabled cached body is refetched once the folder resolves to Junk", async () => {
    cache().set("a\u0000Spam\u00001\u00007", detail("shown", IMG));
    mail.folders = { a: folders("junk") };
    const get = vi.spyOn(api, "getMessage").mockResolvedValue(detail("blocked", "<p>x</p>"));
    await mail.open(101);
    expect(get).toHaveBeenCalledTimes(1);
    expect(mail.detail?.remoteImages).toBe("blocked");
    expect(mail.detail?.html).not.toContain("img.example");
  });

  it("a cached body is still served outside Junk", async () => {
    cache().set("a\u0000Spam\u00001\u00007", detail("shown", IMG));
    const get = vi.spyOn(api, "getMessage");
    await mail.open(101);
    expect(get).not.toHaveBeenCalled();
    expect(mail.detail?.html).toContain("img.example");
  });

  it("a folder list refresh that makes the folder Junk drops the image-enabled body", async () => {
    cache().set("a\u0000Spam\u00001\u00007", detail("shown", IMG));
    cache().set("a\u0000Other\u00002\u00007", detail("shown", IMG));
    vi.spyOn(api, "listFolders").mockResolvedValue(folders("junk") as never);
    await mail.loadFolders("a");
    expect([...cache().keys()]).toEqual(["a\u0000Other\u00002\u00007"]);
  });
});
