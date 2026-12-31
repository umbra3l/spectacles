import { afterEach, describe, expect, it } from "vitest";
import { isInteractiveTarget, isTouchLayout } from "./platform";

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

type FakeNode = {
  tag?: string;
  contenteditable?: boolean;
  href?: boolean;
  parentElement: FakeNode | null;
  closest?: (selector: string) => FakeNode | null;
};

// Minimal stand-in for Element.closest so the helper can run without a DOM.
function fakeElement(
  tag: string,
  options: { contenteditable?: boolean; href?: boolean; inside?: FakeNode } = {},
): FakeNode {
  const self: FakeNode = {
    tag,
    contenteditable: options.contenteditable,
    href: options.href,
    parentElement: options.inside ?? null,
    closest(selector: string): FakeNode | null {
      for (let node: FakeNode | null = self; node; node = node.parentElement) {
        const matched = selector.split(",").some((part) => {
          const rule = part.trim();
          if (rule === "[contenteditable]") return node?.contenteditable === true;
          if (rule === "a[href]") return node?.tag === "a" && node.href === true;
          return node?.tag === rule;
        });
        if (matched) return node;
      }
      return null;
    },
  };
  return self;
}

describe("isInteractiveTarget", () => {
  it("suppresses shortcuts for form controls and activatable elements", () => {
    for (const tag of ["input", "textarea", "select", "button", "summary"]) {
      expect(isInteractiveTarget(fakeElement(tag))).toBe(true);
    }
    expect(isInteractiveTarget(fakeElement("a", { href: true }))).toBe(true);
    expect(isInteractiveTarget(fakeElement("a"))).toBe(false);
  });

  it("treats contenteditable regions and their descendants as editable", () => {
    const editable = fakeElement("div", { contenteditable: true });
    expect(isInteractiveTarget(editable)).toBe(true);
    expect(isInteractiveTarget(fakeElement("span", { inside: editable }))).toBe(true);
    expect(isInteractiveTarget(fakeElement("div"))).toBe(false);
  });

  it("looks through Text nodes via parentElement", () => {
    expect(isInteractiveTarget({ parentElement: fakeElement("textarea") })).toBe(true);
    expect(isInteractiveTarget({ parentElement: fakeElement("div") })).toBe(false);
    expect(isInteractiveTarget({ parentElement: null })).toBe(false);
  });

  it("is false for non-interactive and non-element targets", () => {
    expect(isInteractiveTarget(fakeElement("body"))).toBe(false);
    expect(isInteractiveTarget(null)).toBe(false);
    expect(isInteractiveTarget(undefined)).toBe(false);
    expect(isInteractiveTarget("textarea")).toBe(false);
    expect(isInteractiveTarget(42)).toBe(false);
  });
});
