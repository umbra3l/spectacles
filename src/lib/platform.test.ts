import { afterEach, describe, expect, it } from "vitest";
import { isTouchLayout } from "./platform";

// vitest runs in node (no DOM); stub the bits of window the helper reads.
function stubWindow(coarse: boolean, innerWidth: number) {
  (globalThis as Record<string, unknown>).window = {
    matchMedia: (query: string) => ({ matches: coarse && query === "(pointer: coarse)" }),
    innerWidth,
  };
}

afterEach(() => {
  delete (globalThis as Record<string, unknown>).window;
});

describe("isTouchLayout", () => {
  it("is false when there is no window (SSR/node)", () => {
    expect(isTouchLayout()).toBe(false);
  });

  it("is true on a coarse pointer regardless of width", () => {
    stubWindow(true, 1400);
    expect(isTouchLayout()).toBe(true);
  });

  it("is true at phone width even with a fine pointer", () => {
    stubWindow(false, 360);
    expect(isTouchLayout()).toBe(true);
    stubWindow(false, 760);
    expect(isTouchLayout()).toBe(true);
  });

  it("is false on a wide fine-pointer desktop", () => {
    stubWindow(false, 761);
    expect(isTouchLayout()).toBe(false);
    stubWindow(false, 1400);
    expect(isTouchLayout()).toBe(false);
  });
});
