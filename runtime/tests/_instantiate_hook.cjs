const fs = require('fs');
const log = process.env.ASTRIXA_TEST_INSTANTIATE_LOG;
if (log) {
  const orig = WebAssembly.instantiate;
  WebAssembly.instantiate = async function (...args) {
    fs.appendFileSync(log, 'instantiate\n');
    return orig.apply(this, args);
  };
}
