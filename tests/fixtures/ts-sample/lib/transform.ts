import { pad, type Id } from './util.js';

/** Normalize a raw record into a display name. */
export function transformRecord(raw: string): string {
  const id: Id = raw.trim();
  return pad(String(id));
}
