import { describe, expect, it } from "vitest";
import { parseTheme, resolveTheme } from "./theme";

describe("parseTheme", () => {
  it("accepts only light/dark, everything else is auto", () => {
    expect(parseTheme("light")).toBe("light");
    expect(parseTheme("dark")).toBe("dark");
    expect(parseTheme("auto")).toBe("auto");
    expect(parseTheme(null)).toBe("auto");
    expect(parseTheme(undefined)).toBe("auto");
    expect(parseTheme("sepia")).toBe("auto");
  });
});

describe("resolveTheme", () => {
  it("follows the OS preference in auto", () => {
    expect(resolveTheme("auto", true)).toBe("dark");
    expect(resolveTheme("auto", false)).toBe("light");
  });

  it("honours an explicit choice regardless of OS preference", () => {
    expect(resolveTheme("light", true)).toBe("light");
    expect(resolveTheme("dark", false)).toBe("dark");
  });
});
