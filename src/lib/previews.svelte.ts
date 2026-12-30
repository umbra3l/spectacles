import { invoke } from "@tauri-apps/api/core";

export type PreviewState = string | null | undefined;

const MAX_CONCURRENT = 2;
const queue: string[] = [];
const queued = new Set<string>();
let running = 0;

/** Reactive cache: undefined = not requested, null = unavailable, string = JPEG data URL. */
export const previews = $state<Record<string, PreviewState>>({});

export function canHavePreview(format: string): boolean {
  return format === "pdf" || format === "epub";
}

function pump() {
  while (running < MAX_CONCURRENT && queue.length > 0) {
    const hash = queue.shift()!;
    queued.delete(hash);
    if (hash in previews) continue;
    running += 1;
    void (async () => {
      try {
        const data = await invoke<string | null>("ensure_preview", { hash });
        previews[hash] = data ?? null;
      } catch {
        previews[hash] = null;
      } finally {
        running -= 1;
        pump();
      }
    })();
  }
}

export function ensurePreview(hash: string, format: string) {
  if (!canHavePreview(format)) return;
  if (hash in previews || queued.has(hash)) return;
  queued.add(hash);
  queue.push(hash);
  pump();
}
