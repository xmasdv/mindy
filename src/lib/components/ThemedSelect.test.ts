// @vitest-environment happy-dom
import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { tick } from "svelte";
import { describe, expect, it, vi } from "vitest";
import ThemedSelect from "./ThemedSelect.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const options = [
  { value: "a", label: "Apple" },
  { value: "b", label: "Banana" },
  { value: "c", label: "Cherry" },
];
function setup(value = "b") {
  const onchange = vi.fn();
  render(ThemedSelect, { value, options, label: "Fruit", onchange });
  return { onchange, trigger: screen.getByRole("button", { name: "Fruit" }) };
}

describe("ThemedSelect", () => {
  it("is a button with listbox semantics, never a native select", async () => {
    const { trigger } = setup();
    expect(document.querySelector("select")).toBeNull();
    expect(trigger.getAttribute("aria-haspopup")).toBe("listbox");
    expect(trigger.getAttribute("aria-expanded")).toBe("false");
    expect(trigger.textContent).toContain("Banana");
    await userEvent.click(trigger);
    await tick();
    expect(trigger.getAttribute("aria-expanded")).toBe("true");
    const box = screen.getByRole("listbox", { name: "Fruit" });
    expect(trigger.getAttribute("aria-controls")).toBe(box.id);
    const opts = screen.getAllByRole("option");
    expect(opts.map((o) => o.textContent?.trim())).toEqual(["Apple", "Banana", "Cherry"]);
    expect(opts.map((o) => o.getAttribute("aria-selected"))).toEqual(["false", "true", "false"]);
    // Focus stays on the listbox; the current option is announced through aria-activedescendant.
    expect(document.activeElement).toBe(box);
    expect(box.getAttribute("aria-activedescendant")).toBe(opts[1].id);
  });

  it("arrows move the active option (wrapping), Home/End jump, Enter selects and closes", async () => {
    const user = userEvent.setup();
    const { onchange, trigger } = setup();
    await user.click(trigger);
    await tick();
    const box = screen.getByRole("listbox");
    const active = () => document.getElementById(box.getAttribute("aria-activedescendant")!)?.textContent?.trim();
    await user.keyboard("{ArrowDown}");
    expect(active()).toBe("Cherry");
    await user.keyboard("{ArrowDown}");
    expect(active()).toBe("Apple");
    await user.keyboard("{End}");
    expect(active()).toBe("Cherry");
    await user.keyboard("{Home}");
    expect(active()).toBe("Apple");
    await user.keyboard("c");
    expect(active()).toBe("Cherry");
    await user.keyboard("{Enter}");
    expect(onchange).toHaveBeenCalledExactlyOnceWith("c");
    await tick();
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(document.activeElement).toBe(trigger);
  });

  it("Escape closes without changing the value and returns focus to the trigger", async () => {
    const user = userEvent.setup();
    const { onchange, trigger } = setup();
    trigger.focus();
    await user.keyboard("{ArrowDown}");
    await tick();
    expect(screen.getByRole("listbox")).toBeTruthy();
    await user.keyboard("{Escape}");
    await tick();
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(trigger.getAttribute("aria-expanded")).toBe("false");
    expect(onchange).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(trigger);
  });

  it("clicking an option selects it", async () => {
    const user = userEvent.setup();
    const { onchange, trigger } = setup();
    await user.click(trigger);
    await tick();
    await user.click(screen.getByRole("option", { name: "Apple" }));
    expect(onchange).toHaveBeenCalledExactlyOnceWith("a");
  });

  it("a disabled select does not open", async () => {
    render(ThemedSelect, { value: "a", options, label: "Off", disabled: true, onchange: vi.fn() });
    await userEvent.click(screen.getByRole("button", { name: "Off" }));
    expect(screen.queryByRole("listbox")).toBeNull();
  });
});
