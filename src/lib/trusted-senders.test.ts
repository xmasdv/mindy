import { describe, expect, it } from "vitest";
import { filterSenders, sortSenders } from "./trusted-senders";

const list = ["zed@Acme.com", "bob@news.example.org", "Ana@acme.com", "carl@other.io"];

describe("trusted senders", () => {
  it("sorts alphabetically ignoring case without mutating", () => {
    const copy = [...list];
    expect(sortSenders(list)).toEqual(["Ana@acme.com", "bob@news.example.org", "carl@other.io", "zed@Acme.com"]);
    expect(list).toEqual(copy);
  });
  it("returns everything sorted for a blank query", () => {
    expect(filterSenders(list, "  ")).toEqual(sortSenders(list));
  });
  it("matches email substrings case-insensitively", () => {
    expect(filterSenders(list, "ANA")).toEqual(["Ana@acme.com"]);
  });
  it("matches by domain", () => {
    expect(filterSenders(list, "@acme.com")).toEqual(["Ana@acme.com", "zed@Acme.com"]);
    expect(filterSenders(list, "example.org")).toEqual(["bob@news.example.org"]);
  });
  it("returns empty when nothing matches", () => {
    expect(filterSenders(list, "nope")).toEqual([]);
  });
});
