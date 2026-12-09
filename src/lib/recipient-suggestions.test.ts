import { describe, expect, it } from "vitest";
import { filterSuggestions, insertSuggestion, suggestionsForAccount } from "./recipient-suggestions";
import { parseAddressList } from "./format";

const addresses = [
  { name: "Alice Smith", email: "Alice@example.com" },
  { name: null, email: "alice@EXAMPLE.com" },
  { name: "Bob", email: "bob@example.com" },
];

describe("recipient suggestions", () => {
  it("filters names and emails case-insensitively and deduplicates addresses", () => {
    expect(filterSuggestions(addresses, "ali")).toEqual([addresses[0]]);
    expect(filterSuggestions(addresses, "BOB@")).toEqual([addresses[2]]);
    expect(filterSuggestions(addresses, "")).toEqual([]);
  });
  it("preserves manually typed comma-separated recipients when accepting a suggestion", () => {
    const manual = 'first@example.com, "Doe, Jane" <jane@example.com>, ali';
    const result = insertSuggestion(manual, manual.length, addresses[0]);
    expect(parseAddressList(result.value)).toEqual(["first@example.com", '"Doe, Jane" <jane@example.com>', "Alice Smith <Alice@example.com>"]);
    expect(result.cursor).toBe(result.value.length);
  });
  it("uses only the selected account when switching, with no fallback", () => {
    const memory = { first: [addresses[0]], second: [addresses[2]] };
    expect(suggestionsForAccount(memory, "first", "example")).toEqual([addresses[0]]);
    expect(suggestionsForAccount(memory, "second", "example")).toEqual([addresses[2]]);
    expect(suggestionsForAccount(memory, "missing", "example")).toEqual([]);
    expect(suggestionsForAccount(memory, "first", "example")).toEqual([addresses[0]]);
  });
  it("replaces only the recipient at the cursor", () => {
    expect(insertSuggestion("first@example.com, ali, last@example.com", 22, addresses[0])).toEqual({ value: "first@example.com, Alice Smith <Alice@example.com>, last@example.com", cursor: 50 });
  });
});
