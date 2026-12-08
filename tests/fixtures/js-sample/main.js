// Entry point for the js-sample fixture: imports helpers, formats a
// record, and prints it.
import { transformRecord } from './lib/transform.js';
import { formatName } from './lib/format.js';
import * as util from './lib/util.js';

/** Render one input line for display. */
function render(line) {
  const rec = transformRecord(line);
  const name = formatName(rec);
  return util.decorate(name);
}

function helper() {
  console.log('done');
}

function main() {
  const out = render('  hello  ');
  console.log(out);
  helper();
  missingCall();
}

if (require.main === module) {
  main();
}
