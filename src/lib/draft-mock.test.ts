import { describe, expect, it } from "vitest";
import { mockInvoke } from "./mock";
import type { DraftDetail, DraftSaved, MessagePage, OutgoingMessage } from "./types";

const base: OutgoingMessage = {
  accountId: "demo-1", identityId: "demo-alias-1", to: ["Bob <bob@example.test>"], cc: [], bcc: ["hidden@example.test"],
  subject: "Draft subject", body: "hello", html: "<p>hello</p>", inReplyTo: null, references: [],
};
const refOf = (uid: number, accountId = "demo-1") => ({ accountId, folder: "Drafts", uid, uidValidity: 1 });
const drafts = async () => (await mockInvoke("list_messages", { accountId: "demo-1", folder: "Drafts", page: 0, pageSize: 100 }) as MessagePage).messages;

describe("browser draft workflow", () => {
  it("replaces a draft, resumes it with recipients, identity and body, and deletes it", async () => {
    const before = (await drafts()).length;
    const first = await mockInvoke("save_draft", { message: base, previous: null }) as DraftSaved;
    expect(first.previousRemoved).toBe(false);
    expect((await drafts()).length).toBe(before + 1);
    const second = await mockInvoke("save_draft", { message: { ...base, subject: "Edited" }, previous: first.draft }) as DraftSaved;
    expect(second.draft!.uid).not.toBe(first.draft!.uid);
    expect(second.previousRemoved).toBe(true);
    const list = await drafts();
    expect(list.length).toBe(before + 1);
    expect(list.some((m) => m.uid === first.draft!.uid)).toBe(false);
    const detail = await mockInvoke("get_draft", { draft: second.draft, allowRemoteImages: true }) as DraftDetail;
    expect(detail.message.subject).toBe("Edited");
    expect(detail.message.to[0]).toEqual({ name: "Bob", email: "bob@example.test" });
    expect(detail.bcc[0].email).toBe("hidden@example.test");
    expect(detail.identityId).toBe("demo-alias-1");
    expect(detail.message.html).toBe("<p>hello</p>");
    expect(await mockInvoke("delete_draft", { draft: second.draft })).toBe(true);
    expect((await drafts()).length).toBe(before);
    expect(await mockInvoke("delete_draft", { draft: second.draft })).toBe(false);
  });

  it("sending removes the draft; a rejected identity saves nothing", async () => {
    const saved = await mockInvoke("save_draft", { message: base, previous: null }) as DraftSaved;
    const count = (await drafts()).length;
    await mockInvoke("send_message", { message: { ...base, draft: saved.draft } });
    expect((await drafts()).length).toBe(count - 1);
    await expect(mockInvoke("save_draft", { message: { ...base, identityId: "nope" }, previous: null })).rejects.toMatchObject({ kind: "not_found", detail: "identity" });
    expect((await drafts()).length).toBe(count - 1);
  });

  it("refuses to delete a draft of another folder generation and never removes another account's draft", async () => {
    const saved = await mockInvoke("save_draft", { message: base, previous: null }) as DraftSaved;
    const count = (await drafts()).length;
    await expect(mockInvoke("delete_draft", { draft: { ...saved.draft, uidValidity: 99 } })).rejects.toMatchObject({ kind: "stale_folder" });
    // A draft ref without its generation is not even accepted.
    await expect(mockInvoke("delete_draft", { draft: { accountId: "demo-1", folder: "Drafts", uid: saved.draft!.uid } })).rejects.toMatchObject({ kind: "invalid" });
    expect((await drafts()).length).toBe(count);
    // Saving for another account never removes the previous account's draft.
    const other = await mockInvoke("save_draft", { message: { ...base, accountId: "demo-2", identityId: null }, previous: saved.draft }) as DraftSaved;
    expect(other.previousRemoved).toBe(false);
    expect((await drafts()).length).toBe(count);
    expect(refOf(1).accountId).toBe("demo-1");
  });

  it("keeps remote images blocked when resuming a draft unless approved", async () => {
    const html = '<p>hi</p><img src="https://track.example/p.gif" width="1" height="1">';
    const saved = await mockInvoke("save_draft", { message: { ...base, html }, previous: null }) as DraftSaved;
    const blocked = await mockInvoke("get_draft", { draft: saved.draft }) as DraftDetail;
    expect(blocked.message.remoteImages).toBe("blocked");
    expect(blocked.message.html).not.toContain("track.example");
    const shown = await mockInvoke("get_draft", { draft: saved.draft, allowRemoteImages: true }) as DraftDetail;
    expect(shown.message.remoteImages).toBe("shown");
    expect(shown.message.html).toContain("track.example");
  });
});
