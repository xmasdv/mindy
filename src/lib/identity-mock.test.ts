import { describe, expect, it } from "vitest";
import { mockInvoke } from "./mock";
import type { Identity, OutgoingMessage } from "./types";

describe("browser identity workflow", () => {
  it("creates, edits, selects and deletes only within the synthetic account", async () => {
    const draft: Identity = { id: "", displayName: "Test", email: "test@example.test", replyTo: "reply@example.test" };
    const saved = await mockInvoke("save_identity", { accountId: "demo-1", identity: draft }) as Identity;
    const edited = await mockInvoke("save_identity", { accountId: "demo-1", identity: { ...saved, replyTo: null } }) as Identity;
    expect(edited.replyTo).toBeNull();
    const list = await mockInvoke("list_identities", { accountId: "demo-1" }) as Identity[];
    expect(list).toContainEqual(edited);
    expect(await mockInvoke("list_identities", { accountId: "demo-2" })).not.toContainEqual(edited);
    const message: OutgoingMessage = { accountId: "demo-1", identityId: saved.id, to: ["to@example.test"], cc: [], bcc: [], subject: "Test", body: "Hello", inReplyTo: "id@example.test", references: [], attachments: [{ path: "synthetic" }] };
    expect(await mockInvoke("send_message", { message })).toEqual({ answered: "none" });
    expect(await mockInvoke("send_message", { message: { ...message, identityId: null } })).toEqual({ answered: "none" });
    await expect(mockInvoke("send_message", { message: { ...message, accountId: "demo-2" } })).rejects.toMatchObject({ kind: "not_found", detail: "identity" });
    await expect(mockInvoke("delete_identity", { accountId: "demo-2", id: saved.id })).rejects.toMatchObject({ kind: "not_found", detail: "identity" });
    await mockInvoke("delete_identity", { accountId: "demo-1", id: saved.id });
    await expect(mockInvoke("send_message", { message })).rejects.toMatchObject({ kind: "not_found", detail: "identity" });
  });
});
