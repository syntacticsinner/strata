// Entry point for the ts-sample fixture.
import { transformRecord } from './lib/transform.js';
import { decorate } from './lib/util.js';

/** Render one input line for display. */
function render(line: string): string {
  const name = transformRecord(line);
  return decorate(name);
}

function helper(): void {
  console.log('done');
}

export function main(): void {
  const out = render('  hello  ');
  console.log(out);
  helper();
}

main();
