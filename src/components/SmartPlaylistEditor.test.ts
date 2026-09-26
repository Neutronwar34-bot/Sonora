import { describe, expect, it } from "vitest";
import { defaultValue, FIELDS, isComplete, OPS } from "./SmartPlaylistEditor";

describe("smart playlist editor helpers", () => {
  it("offers operators for every field kind", () => {
    for (const f of FIELDS) expect(OPS[f.kind].length).toBeGreaterThan(0);
  });

  it("picks values that fit the field and operator", () => {
    expect(defaultValue("liked", "is")).toBe(true);
    expect(defaultValue("added_at", "in_last_days")).toBe(30);
    expect(defaultValue("duration_ms", "between")).toEqual([240_000, 480_000]);
    expect(defaultValue("artist", "contains")).toBe("");
  });

  it("needs text in text rules", () => {
    const base = { match: "all" as const, sort: null, limit: null };
    expect(isComplete({ ...base, rules: [{ field: "artist", op: "contains", value: " " }] })).toBe(
      false,
    );
    expect(
      isComplete({ ...base, rules: [{ field: "artist", op: "contains", value: "muse" }] }),
    ).toBe(true);
    expect(isComplete({ ...base, rules: [] })).toBe(true);
  });
});
