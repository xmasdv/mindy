// @vitest-environment happy-dom
import { cleanup, render } from "@testing-library/svelte";
import { afterEach, describe, expect, it } from "vitest";
import Icon from "./Icon.svelte";

afterEach(cleanup);

describe("Icon", () => {
  it("renders three solid vertical circles for the more icon", () => {
    const { container } = render(Icon, { props: { name: "more", size: 16 } });
    const svg = container.querySelector("svg");
    expect(svg).not.toBeNull();
    expect(container.querySelector("path")).toBeNull();
    const circles = [...container.querySelectorAll("circle")];
    expect(circles).toHaveLength(3);
    expect(circles.map((c) => [c.getAttribute("cx"), c.getAttribute("cy"), c.getAttribute("r")])).toEqual([
      ["12", "5", "1.85"],
      ["12", "12", "1.85"],
      ["12", "19", "1.85"],
    ]);
    for (const circle of circles) {
      expect(circle.getAttribute("fill")).toBe("currentColor");
      expect(circle.getAttribute("stroke")).toBe("none");
    }
  });

  it("renders six solid circles for the grip icon", () => {
    const { container } = render(Icon, { props: { name: "grip", size: 16 } });
    expect(container.querySelector("path")).toBeNull();
    const circles = [...container.querySelectorAll("circle")];
    expect(circles).toHaveLength(6);
    for (const circle of circles) {
      expect(circle.getAttribute("r")).toBe("1.3");
      expect(circle.getAttribute("fill")).toBe("currentColor");
      expect(circle.getAttribute("stroke")).toBe("none");
    }
  });
});
