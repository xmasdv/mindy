import { describe, expect, it } from "vitest";
import { dragBadgeText, dropTargetAt, movePath } from "./drag-move";

const fake = (dataset: Record<string, string> | null) => ({
  closest: () => (dataset ? { dataset } : null),
}) as unknown as Element;

describe("drag-move helpers", () => {
  it("resolves the folder under the cursor from coordinates", () => {
    const at = (x: number, y: number) => (x === 5 && y === 6 ? fake({ moveAccount: "a", moveFolder: "Archive" }) : fake(null));
    expect(dropTargetAt(5, 6, at)).toEqual({ accountId: "a", folder: "Archive" });
    expect(dropTargetAt(1, 1, at)).toBeNull();
    expect(dropTargetAt(1, 1, () => null)).toBeNull();
    expect(dropTargetAt(1, 1, () => fake({ moveAccount: "a" }))).toBeNull();
  });
  it("picks the cross-account path only for another account", () => {
    expect(movePath("a", "a")).toBe("same-account");
    expect(movePath("a", "b")).toBe("cross-account");
  });
  it("words the badge in both languages", () => {
    expect(dragBadgeText(1, false)).toBe("Move 1 email");
    expect(dragBadgeText(3, false)).toBe("Move 3 emails");
    expect(dragBadgeText(1, true)).toBe("Mover 1 correo");
    expect(dragBadgeText(3, true)).toBe("Mover 3 correos");
  });
});
