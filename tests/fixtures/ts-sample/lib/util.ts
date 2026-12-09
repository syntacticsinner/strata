// Small TS helpers for the ts-sample fixture.

export interface Named {
  name: string;
}

export enum Kind {
  Text,
  Number,
}

export type Id = string | number;

/** Pad a label to width. */
export function pad(label: string, width: number = 10): string {
  return label.padEnd(width, ' ');
}

export function decorate(name: string): string {
  return `[${name}]`;
}
