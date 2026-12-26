import test from 'node:test';
import assert from 'node:assert/strict';
import path from 'node:path';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const root = path.resolve(path.dirname(new URL(import.meta.url).pathname), '../..');

const openRt = require(path.join(root, 'runtime/run.js'));
const secureRt = require(path.join(root, 'runtime/run_secure.js'));
const contractRt = require(path.join(root, 'runtime/run_contract.js'));

function resetGlobals({ gas = 1_000_000 } = {}) {
  global.__ax_storage_maps = new Map();
  global.__ax_storage = new Map();
  global.__ax_gas_left = gas;
}

function getEnvs() {
  return {
    'node-open': openRt.astrixaStdlib.env,
    'node-secure': secureRt.astrixaStdlib.env,
    'node-contract-runner': contractRt.buildImportObject({ quiet: true }).env,
  };
}

function runSequence(env) {
  const g = (mapId, key) => env.storage_map_get(mapId, key) | 0;
  const s = (mapId, key, value) => { env.storage_map_set(mapId, key, value); };

  const out = {};

  // 1. Missing key returns 0.
  out.missing = g(1, 12345);

  // 2-4. Int keys 0,1,-1
  s(1, 0, 42);
  out.int0 = g(1, 0);
  s(1, 1, 7);
  out.int1 = g(1, 1);
  s(1, -1, 99);
  out.intNeg1 = g(1, -1);

  // 5. Bool-as-i32 keys 0 and 1 remain independently addressable.
  s(5, 0, 11);
  s(5, 1, 22);
  out.bool0 = g(5, 0);
  out.bool1 = g(5, 1);

  // 6. Distinct Address handles 100 and 200 remain independently addressable.
  s(6, 100, 5);
  s(6, 200, 6);
  out.addr100 = g(6, 100);
  out.addr200 = g(6, 200);

  // 7. Repeated writes overwrite.
  s(7, 7, 1);
  const beforeOverwrite = g(7, 7);
  s(7, 7, 2);
  out.overwriteBefore = beforeOverwrite;
  out.overwriteAfter = g(7, 7);
  out.overwriteAfterReadAgain = g(7, 7);

  // 8. Multiple distinct keys within one map remain isolated.
  s(8, 0, 10);
  s(8, 1, 20);
  s(8, -1, 30);
  s(8, 100, 40);
  s(8, 200, 50);
  out.multi = {
    k0: g(8, 0),
    k1: g(8, 1),
    kNeg1: g(8, -1),
    k100: g(8, 100),
    k200: g(8, 200),
  };

  // 9. Separate map IDs do not share entries.
  s(1, 9, 111);
  s(2, 9, 222);
  out.mapId1 = g(1, 9);
  out.mapId2 = g(2, 9);

  // 10. Missing key in one map does not read another map's value.
  s(10, 55, 9);
  out.otherMapMissing = g(11, 55);
  out.sourceMapPresent = g(10, 55);

  // 11. Map ID 0 and -1 work consistently if supported by current host hooks.
  s(0, 1, 3);
  s(-1, 1, 4);
  out.mapId0 = g(0, 1);
  out.mapIdNeg1 = g(-1, 1);

  return out;
}

const EXPECTED = {
  missing: 0,
  int0: 42,
  int1: 7,
  intNeg1: 99,
  bool0: 11,
  bool1: 22,
  addr100: 5,
  addr200: 6,
  overwriteBefore: 1,
  overwriteAfter: 2,
  overwriteAfterReadAgain: 2,
  multi: { k0: 10, k1: 20, kNeg1: 30, k100: 40, k200: 50 },
  mapId1: 111,
  mapId2: 222,
  otherMapMissing: 0,
  sourceMapPresent: 9,
  mapId0: 3,
  mapIdNeg1: 4,
};

test('storage_map_get/set host-hook conformance across runtimes (i32-domain keys)', () => {
  const envs = getEnvs();
  const results = {};

  for (const [name, env] of Object.entries(envs)) {
    // Isolation/reset per runtime scenario.
    resetGlobals({ gas: 1_000_000 });
    const result = runSequence(env);
    results[name] = result;
    assert.deepEqual(result, EXPECTED, `${name} logical results`);
  }

  // Cross-runtime logical equivalence (ignore internal key encoding and gas accounting).
  assert.deepEqual(results['node-open'], results['node-secure']);
  assert.deepEqual(results['node-open'], results['node-contract-runner']);
  assert.deepEqual(results['node-secure'], results['node-contract-runner']);
});
