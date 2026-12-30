export type BookFormat = "epub" | "pdf" | "markdown" | "txt";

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
