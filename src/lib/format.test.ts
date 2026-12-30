import { describe, expect, it } from "vitest";
import { formatBytes, formatFormat, titleFromPath } from "./format";

describe("titleFromPath", () => {
  it("drops directories and the final extension", () => {
    expect(titleFromPath("/home/reader/books/Novel.epub")).toBe("Novel");
    expect(titleFromPath("C:\\Books\\Some Paper.pdf")).toBe("Some Paper");
  });

  it("keeps extensionless and dotfile names readable", () => {
    expect(titleFromPath("/books/README")).toBe("README");
    expect(titleFromPath("/books/.gitignore")).toBe(".gitignore");
    expect(titleFromPath("/books/.hidden.md")).toBe(".hidden");
  });
});

describe("formatBytes", () => {
  it("uses binary units with sensible precision", () => {
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1024)).toBe("1.0 KB");
    expect(formatBytes(15 * 1024)).toBe("15 KB");
    expect(formatBytes(3 * 1024 * 1024)).toBe("3.0 MB");
  });

  it("rejects nonsense", () => {
    expect(formatBytes(-1)).toBe("—");
  });
});

describe("formatFormat", () => {
  it("shortens markdown and uppercases the rest", () => {
    expect(formatFormat("markdown")).toBe("MD");
    expect(formatFormat("epub")).toBe("EPUB");
    expect(formatFormat("pdf")).toBe("PDF");
  });
});
