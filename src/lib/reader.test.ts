import { describe, expect, it } from "vitest";
import { formatPercent, makeScrollLocator, parseScrollRatio, scrollRatio } from "./reader";

describe("scrollRatio", () => {
  it("is 0 when there is nothing to scroll", () => {
    expect(scrollRatio(0, 500, 500)).toBe(0);
    expect(scrollRatio(10, 400, 500)).toBe(0);
  });

  it("maps scroll position into 0..1 and clamps overscroll", () => {
    expect(scrollRatio(0, 1500, 500)).toBe(0);
    expect(scrollRatio(500, 1500, 500)).toBe(0.5);
    expect(scrollRatio(1000, 1500, 500)).toBe(1);
    expect(scrollRatio(1200, 1500, 500)).toBe(1);
    expect(scrollRatio(Number.NaN, 1500, 500)).toBe(0);
  });
});

describe("locators", () => {
  it("round-trips a ratio", () => {
    const locator = makeScrollLocator(0.423456);
    expect(locator).toBe('{"kind":"scroll","ratio":0.4235}');
    expect(parseScrollRatio(locator)).toBeCloseTo(0.4235);
  });

  it("clamps out-of-range and invalid values", () => {
    expect(parseScrollRatio(makeScrollLocator(2))).toBe(1);
    expect(parseScrollRatio(makeScrollLocator(-1))).toBe(0);
    expect(parseScrollRatio("not json", 0.3)).toBe(0.3);
    expect(parseScrollRatio('{"kind":"cfi","value":"x"}', 0.25)).toBe(0.25);
    expect(parseScrollRatio(null, 0.8)).toBe(0.8);
  });
});

describe("formatPercent", () => {
  it("prints clamped whole percentages", () => {
    expect(formatPercent(0)).toBe("0%");
    expect(formatPercent(0.425)).toBe("43%");
    expect(formatPercent(1)).toBe("100%");
    expect(formatPercent(3)).toBe("100%");
  });
});
