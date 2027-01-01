import { describe, expect, it } from "vitest";
import {
  allSelected,
  pruneHashes,
  shareableHashes,
  toggleAllHashes,
  toggleHashed,
} from "./selection";

const local = { hash: "local", downloaded: true };
const legacy = { hash: "legacy" };
const cloud = { hash: "cloud", downloaded: false };

describe("toggleHashed", () => {
  it("adds a hash that is not selected", () => {
    expect(toggleHashed([], "a")).toEqual(["a"]);
    expect(toggleHashed(["a"], "b")).toEqual(["a", "b"]);
  });

  it("removes a hash that is already selected without mutating the input", () => {
    const before = ["a", "b"];
    expect(toggleHashed(before, "a")).toEqual(["b"]);
    expect(before).toEqual(["a", "b"]);
  });
});

describe("pruneHashes", () => {
  it("keeps only hashes that still exist, preserving order", () => {
    expect(pruneHashes(["c", "a", "x"], [{ hash: "a" }, { hash: "b" }, { hash: "c" }])).toEqual([
      "c",
      "a",
    ]);
  });

  it("clears everything when the library is empty", () => {
    expect(pruneHashes(["a"], [])).toEqual([]);
  });
});

describe("shareableHashes", () => {
  it("returns only selected books that are on disk", () => {
    expect(shareableHashes([local, legacy, cloud], ["cloud", "local", "legacy"])).toEqual([
      "local",
      "legacy",
    ]);
  });

  it("is empty when only cloud-only books are selected", () => {
    expect(shareableHashes([local, cloud], ["cloud"])).toEqual([]);
  });

  it("ignores selected hashes missing from the library", () => {
    expect(shareableHashes([local], ["gone", "local"])).toEqual(["local"]);
  });
});

describe("allSelected", () => {
  it("is true only when every visible book is selected", () => {
    expect(allSelected([{ hash: "a" }, { hash: "b" }], ["b", "a"])).toBe(true);
    expect(allSelected([{ hash: "a" }, { hash: "b" }], ["a"])).toBe(false);
  });

  it("is false for an empty visible list", () => {
    expect(allSelected([], [])).toBe(false);
  });
});

describe("toggleAllHashes", () => {
  const visible = [{ hash: "a" }, { hash: "b" }];

  it("selects every visible book and keeps hidden selections", () => {
    expect(toggleAllHashes(["hidden"], visible)).toEqual(["hidden", "a", "b"]);
  });

  it("clears only the visible books when all are selected", () => {
    expect(toggleAllHashes(["b", "hidden", "a"], visible)).toEqual(["hidden"]);
  });

  it("does nothing to an empty selection on an empty view", () => {
    expect(toggleAllHashes(["hidden"], [])).toEqual(["hidden"]);
  });
});
