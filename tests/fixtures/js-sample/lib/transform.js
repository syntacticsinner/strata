// Record normalization helpers.

/** transformRecord trims and normalizes a raw input line. */
export function transformRecord(s) {
  let out = s.trim();
  if (out.length === 0) {
    out = 'empty';
  }
  return out.toUpperCase();
}
