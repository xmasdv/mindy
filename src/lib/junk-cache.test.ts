import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { mail } from "./store.svelte";
import { refKey, type Folder, type FolderRole, type MessageDetail } from "./types";
import { live, ref, resetStore, rowKey } from "./test-support";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const SPAM = ref("a", "Spam", 1, 7);
const detail = (remoteImages: "shown" | "blocked", html: string, r = SPAM) =>
  ({ ...r, subject: "s", from: [], to: [], cc: [], replyTo: [], date: null, messageId: null, references: [], html, text: "", attachments: [], remoteImages }) as unknown as MessageDetail;

const OTHER = ref("a", "Other", 2, 7);
const IMG = '<img src="https://img.example/p.png">';
const folders = (role: FolderRole | null): Folder[] => [{ path: "Spam", name: "Spam", delimiter: "/", role, selectable: true }];

let key = "";

describe("cached bodies and Junk", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    mail.list.unified = true;
    mail.list.current = null;
    resetStore(mail);
    mail.list.messages = [live("a", "Spam", 1, 7, { seen: true })];
    key = rowKey(mail.list.messages[0]);
    mail.accounts.folders = { a: folders(null) };
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
  });

  const cache = () => mail.reader.detailCache;

  it("an image-enabled cached body is refetched once the folder resolves to Junk", async () => {
    cache().set(refKey(SPAM), detail("shown", IMG));
    mail.accounts.folders = { a: folders("junk") };
    const get = vi.spyOn(api, "getMessage").mockResolvedValue(detail("blocked", "<p>x</p>"));
    await mail.open(key);
    expect(get).toHaveBeenCalledTimes(1);
    expect(mail.reader.detail?.remoteImages).toBe("blocked");
    expect(mail.reader.detail?.html).not.toContain("img.example");
  });

  it("a cached body is still served outside Junk", async () => {
    cache().set(refKey(SPAM), detail("shown", IMG));
    const get = vi.spyOn(api, "getMessage");
    await mail.open(key);
    expect(get).not.toHaveBeenCalled();
    expect(mail.reader.detail?.html).toContain("img.example");
  });

  it("a folder list refresh that makes the folder Junk drops the image-enabled body", async () => {
    cache().set(refKey(SPAM), detail("shown", IMG));
    cache().set(refKey(OTHER), detail("shown", IMG, OTHER));
    vi.spyOn(api, "listFolders").mockResolvedValue(folders("junk") as never);
    await mail.loadFolders("a");
    expect([...cache().keys()]).toEqual([refKey(OTHER)]);
  });
});
