// @vitest-environment happy-dom
import { cleanup, render, screen } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import ErrorPage from "./+error.svelte";

vi.mock("$app/state", () => ({ page: { status: 500, error: { message: "boom" } } }));
vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("root +error.svelte", () => {
  it("renders a recovery message and reload button instead of SvelteKit's bare 500 page", () => {
    const logged = vi.spyOn(console, "error").mockImplementation(() => {});
    render(ErrorPage);
    expect(screen.getByRole("alert")).toBeTruthy();
    expect(screen.getByRole("heading", { name: "Something went wrong" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Reload" })).toBeTruthy();
    expect(logged).toHaveBeenCalledWith("[mindy] route error", 500, "boom");
  });
});
