import { describe, expect, it } from "vitest";
import { mockInvoke } from "./mock";
import type { MessageDetail, MessagePage } from "./types";

describe("browser preview message actions", () => {
  it("prints the selected synthetic message without remote images or changing its read flag, even for trusted senders", async () => {
    const ref = { accountId: "demo-1", folder: "INBOX", uidValidity: 1, uid: 237 };
    const args = { accountId: ref.accountId, folder: ref.folder, uid: ref.uid };
    const before = await mockInvoke("list_messages", { ...args, page: 0, pageSize: 50 }) as MessagePage;
    const original = before.messages.find((message) => message.uid === args.uid)!;
    await mockInvoke("trust_sender", { email: original.from[0].email });
    try {
      const printed = await mockInvoke("get_print_message", { message: ref, allowRemoteImages: true }) as MessageDetail;
      expect(printed.uid).toBe(args.uid);
      expect(printed.folder).toBe(args.folder);
      expect(printed.subject).toBe(original.subject);
      expect(printed.html).toContain("sample message");
      expect(printed.html).not.toContain("https://example.com/tracker.png");
      expect(printed.remoteImages).toBe("blocked");
      const after = await mockInvoke("list_messages", { ...args, page: 0, pageSize: 50 }) as MessagePage;
      expect(after.messages.find((message) => message.uid === args.uid)?.seen).toBe(original.seen);
      const reader = await mockInvoke("get_message", { message: ref }) as MessageDetail;
      expect(reader.remoteImages).toBe("shown");
      expect(reader.html).toContain("https://example.com/tracker.png");
      const readList = await mockInvoke("list_messages", { ...args, page: 0, pageSize: 50 }) as MessagePage;
      expect(readList.messages.find((message) => message.uid === args.uid)?.seen).toBe(true);
    } finally {
      await mockInvoke("untrust_senders", { emails: [original.from[0].email] });
    }
  });

  it("returns cancellation rather than claiming an export was saved", async () => {
    await expect(mockInvoke("export_message", { message: { accountId: "demo-1", folder: "INBOX", uidValidity: 1, uid: 237 } })).resolves.toBeNull();
  });
});
