import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const root = path.resolve(path.dirname(new URL(import.meta.url).pathname), '../..');
const manifest = JSON.parse(fs.readFileSync(path.join(root, 'spec/abi-conformance.v0.json'), 'utf8'));

function loadEnvs() {
  // Load actual runtime implementations (minimal export seam; no CLI main).
  const open = require(path.join(root, 'runtime/run.js')).astrixaStdlib.env;
  const secure = require(path.join(root, 'runtime/run_secure.js')).astrixaStdlib.env;
  const contract = require(path.join(root, 'runtime/run_contract.js')).buildImportObject({ quiet: true }).env;
  return { 'node-open': open, 'node-secure': secure, 'node-contract-runner': contract };
}

function sigOf(fn) {
  return {
    type: typeof fn,
    arity: typeof fn === 'function' ? fn.length : null,
  };
}

function manifestById() {
  const out = new Map();
  for (const rt of manifest.runtimes) out.set(rt.id, rt);
  return out;
}

test('runtime envs expose manifest-observed imports (presence/arity observation)', () => {
  const envs = loadEnvs();
  const byId = manifestById();
  for (const [id, env] of Object.entries(envs)) {
    const rt = byId.get(id);
    assert.ok(rt, `manifest missing runtime ${id}`);
    for (const imp of rt.observed_env_imports) {
      const name = imp.wasm_import_name || imp.symbol;
      const actual = env[name];
      assert.equal(typeof actual, 'function', `${id} missing function import ${name}`);
      // JS arity is observational only (wrappers/default/rest params may differ).
      if (typeof actual === 'function' && Array.isArray(imp.params)) {
        // Record/assert only when manifest says compatible; otherwise allow divergence.
        if (imp.signature_compatible_with_compiler === 'yes-if-compiler-known') {
          assert.equal(actual.length, imp.params.length, `${id} arity mismatch for ${name} (JS length is observational)`);
        }
      }
    }
  }
});

test('runtime envs do not expose unexpected compiler-known names beyond manifest/legacy aliases', () => {
  const envs = loadEnvs();
  const byId = manifestById();
  const allowedLegacy = new Set(['print', 'println']); // open runtime only
  for (const [id, env] of Object.entries(envs)) {
    const rt = byId.get(id);
    const expected = new Set(rt.observed_env_imports.map((i) => i.wasm_import_name || i.symbol));
    for (const name of Object.keys(env)) {
      if (expected.has(name)) continue;
      if (id === 'node-open' && allowedLegacy.has(name)) continue;
      assert.fail(`${id} exposes unexpected env import ${name}`);
    }
  }
});

test('representative imports resolve via WebAssembly instantiation (smoke, no calls)', async () => {
  const envs = loadEnvs();
  // Use an actual generated WASM fixture from the repo (imports: ai_classify,
  // print_text, println_int, println_text, string_eq). Instantiation only; no
  // export calls, no network, no file mutation.
  const wasm = fs.readFileSync(path.join(root, 'examples/ai_transaction_approval.wasm'));
  for (const p of ['node-open', 'node-secure', 'node-contract-runner']) {
    await WebAssembly.instantiate(wasm, { env: envs[p] });
  }

  // Representative missing-import shape (observational): contract runner does
  // not expose source-named fs_read.
  let missingErr = null;
  try {
    // Minimal module importing env.fs_read (i32)->i32.
    const bytes = new Uint8Array([0,97,115,109,1,0,0,0,1,6,1,96,1,127,1,127,2,13,1,3,101,110,118,7,102,115,95,114,101,97,100,0,0,3,2,1,0,7,8,1,4,109,97,105,110,0,0,10,9,1,7,0,65,0,16,0,15,11]);
    await WebAssembly.instantiate(bytes, { env: envs['node-contract-runner'] });
  } catch (e) {
    missingErr = e;
  }
  assert.ok(missingErr, 'contract runner should fail to resolve fs_read import');
});

test('known profile-specific missing imports are observable (not forced uniform)', () => {
  const envs = loadEnvs();
  // Contract runner intentionally lacks source-named web3/fs imports but has runtime-only stubs.
  for (const name of ['web3_wallet', 'web3_sign', 'fs_read', 'fs_write', 'fs_delete']) {
    assert.equal(typeof envs['node-contract-runner'][name], 'undefined', `contract runner unexpectedly exposes ${name}`);
  }
  for (const name of ['ai_ask', 'web3_get_balance', 'web3_transfer', 'web3_call', 'web3_gas_price']) {
    assert.equal(typeof envs['node-contract-runner'][name], 'function', `contract runner missing runtime-only ${name}`);
  }
  // Secure has fs/web3, open lacks fs.
  for (const name of ['fs_read', 'fs_write', 'fs_delete']) {
    assert.equal(typeof envs['node-secure'][name], 'function');
    assert.equal(typeof envs['node-open'][name], 'undefined');
  }
});
