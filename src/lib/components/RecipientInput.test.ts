// @vitest-environment happy-dom
import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import RecipientInput from "./RecipientInput.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

describe("RecipientInput suggestions", () => {
  it("renders the name and the address as separate elements", async () => {
    const user = userEvent.setup();
    render(RecipientInput, {
      label: "To", id: "to", value: "gra", accountId: "a", placeholder: "",
      memory: { a: [{ name: "Grace Hopper", email: "grace@navy.example" }, { name: "", email: "gra@bare.example" }] },
    });
    await user.click(screen.getByRole("combobox", { name: "To" }));
    const options = await screen.findAllByRole("option");
    const named = options.find((o) => o.textContent?.includes("grace@navy.example"))!;
    expect(named.querySelector("strong")?.textContent).toBe("Grace Hopper");
    expect(named.querySelector(".address")?.textContent).toBe("grace@navy.example");
    expect(named.querySelector("strong")?.contains(named.querySelector(".address"))).toBe(false);
    const bare = options.find((o) => o.textContent?.includes("gra@bare.example"))!;
    expect(bare.querySelector("strong")).toBeNull();
    expect(bare.querySelector(".address")?.textContent).toBe("gra@bare.example");
  });
});
