export type BookFormat = "epub" | "pdf" | "markdown" | "txt";

const MONTHS = [
  "JAN",
  "FEB",
  "MAR",
  "APR",
  "MAY",
  "JUN",
  "JUL",
  "AUG",
  "SEP",
  "OCT",
  "NOV",
  "DEC",
];

export function titleFromPath(path: string): string {
  const name = path.split(/[\\/]/).pop() ?? path;
  const withoutExtension = name.replace(/\.[^.]+$/, "");
  return withoutExtension || name;
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "—";
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = -1;
  do {
    value /= 1024;
    unit += 1;
  } while (value >= 1024 && unit < units.length - 1);
  return `${value >= 10 ? value.toFixed(0) : value.toFixed(1)} ${units[unit]}`;
}

export function formatFormat(format: string): string {
  return format === "markdown" ? "MD" : format.toUpperCase();
}

export function formatName(format: string): string {
  switch (format) {
    case "epub":
      return "EPUB";
    case "pdf":
      return "PDF";
    case "markdown":
      return "Markdown";
    case "txt":
      return "Text";
    default:
      return format.toUpperCase();
  }
}

/** Catalogue-style date: 01 JAN 1970. UTC so the index reads identically everywhere. */
export function formatAdded(unixSeconds: number): string {
  if (!Number.isFinite(unixSeconds)) return "—";
  const date = new Date(unixSeconds * 1000);
  if (Number.isNaN(date.getTime())) return "—";
  const day = String(date.getUTCDate()).padStart(2, "0");
  return `${day} ${MONTHS[date.getUTCMonth()]} ${date.getUTCFullYear()}`;
}
