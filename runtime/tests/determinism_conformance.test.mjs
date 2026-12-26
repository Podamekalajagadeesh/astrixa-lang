import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const root = path.resolve(path.dirname(new URL(import.meta.url).pathname), '../..');
const openRt = require(path.join(root, 'runtime/run.js'));
const secureRt = require(path.join(root, 'runtime/run_secure.js'));
const contractRt = require(path.join(root, 'runtime/run_contract.js'));
const { createProvider: createAiProvider } = require(path.join(root, 'runtime/ai_provider.js'));
const { createProvider: createWeb3Provider } = require(path.join(root, 'runtime/web3_provider.js'));
const manifest = JSON.parse(fs.readFileSync(path.join(root, 'spec/abi-conformance.v0.json'), 'utf8'));

function envs() {
  return {
    'node-open': openRt.astrixaStdlib.env,
    'node-secure': secureRt.astrixaStdlib.env,
    'node-contract-runner': contractRt.buildImportObject({ quiet: true }).env,
  };
}

function withSecureContext(capabilities, fn) {
  const mem = new WebAssembly.Memory({ initial: 1 });
  secureRt.__setSecurityContext(new secureRt.SecurityContext(capabilities));
  secureRt.__setMemoryInstance(mem);
  // inert providers to prevent accidental network; tests that need local providers set them explicitly
  secureRt.__setAiProvider({ generate(){throw new Error('network');}, embed(){throw new Error('network');}, classify(){throw new Error('network');} });
  secureRt.__setWeb3Provider({ wallet(){throw new Error('network');}, sign(){throw new Error('network');}, verify(){throw new Error('network');}, keccak(){throw new Error('network');}, balance(){throw new Error('network');}, send(){throw new Error('network');} });
  try { return fn(mem); } finally {
    secureRt.__setSecurityContext(new secureRt.SecurityContext(secureRt.DEFAULT_CAPABILITIES));
    secureRt.__setMemoryInstance(new WebAssembly.Memory({ initial: 1 }));
    secureRt.__setAiProvider(null); secureRt.__setWeb3Provider(null);
  }
}

function writeCString(mem, str, offset = 128) {
  const bytes = Buffer.from(String(str), 'utf8');
  const view = new Uint8Array(mem.buffer);
  view.set(bytes, offset); view[offset + bytes.length] = 0;
  return offset;
}
function readCString(mem, ptr) {
  const bytes = new Uint8Array(mem.buffer);
  let end = ptr; while (end < bytes.length && bytes[end] !== 0) end++;
  return Buffer.from(bytes.subarray(ptr, end)).toString('utf8');
}

test('pure math ops are repeatable for identical inputs (same runtime/engine)', () => {
  for (const [name, env] of Object.entries(envs())) {
    assert.equal(env.abs(-7), 7, name);
    assert.equal(env.abs(-7), env.abs(-7), name);
    assert.equal(env.pow(2, 8), 256, name);
    assert.equal(env.sqrt(81), 9, name);
    assert.equal(env.min(-2, 9), -2, name);
    assert.equal(env.max(-2, 9), 9, name);
    // float edge behavior (observed): sqrt truncates toward zero via |0 in runtimes
    assert.equal(env.sqrt(2), 1, name);
    assert.equal(env.pow(2, 0), 1, name);
  }
});

test('time is wall-clock/environment dependent; sleep is no-op/warning (not deterministic scheduler)', () => {
  for (const [name, env] of Object.entries(envs())) {
    const a = env.time();
    const b = env.time();
    assert.equal(typeof a, 'number');
    assert.equal(typeof b, 'number');
    // Not asserting inequality (same ms possible) but classification is time-dependent.
    assert.ok(Number.isInteger(a));
    // sleep should not throw; contract runner sleep exists as no-op.
    assert.doesNotThrow(() => env.sleep(0));
  }
});

test('rand is nondeterministic across samples (no seed/control exposed)', () => {
  for (const [name, env] of Object.entries(envs())) {
    const samples = Array.from({ length: 32 }, () => env.rand(1000000));
    assert.ok(samples.every((n) => Number.isInteger(n) && n >= 0 && n < 1000000), name);
    // Probabilistic observation: at least two different values expected.
    const uniq = new Set(samples).size;
    assert.ok(uniq > 1, `${name} rand produced constant sample set unexpectedly`);
  }
});

test('hash/sha256/keccak identity and approximation are observable', () => {
  // Known SHA-256("abc") vector
  const sha256Abc = 'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad';
  for (const [name, env] of Object.entries(envs())) {
    const mem = new WebAssembly.Memory({ initial: 1 });
    // open/contract use global memoryInstance; secure uses setter. We test via secure seam for memory-backed funcs.
  }
  withSecureContext([], (mem) => {
    const p = writeCString(mem, 'abc');
    const h = readCString(mem, envs()['node-secure'].hash(p));
    const s = readCString(mem, envs()['node-secure'].sha256(p));
    const k = readCString(mem, envs()['node-secure'].keccak(p)); // logs approximation
    assert.equal(h, sha256Abc);
    assert.equal(s, sha256Abc);
    // Observed: secure keccak() returns SHA-256 hex (approx), not Ethereum Keccak-256.
    assert.equal(k, sha256Abc);
  });

  // Open runtime also uses SHA-256 for hash/sha256 and keccak approximation; verify via direct env with its own memory setup not exported.
  // We avoid mutating open runtime globals; classification uses source inspection + secure observed vector.
});

test('web3.keccak local mode is SHA3-256 approximation, not Ethereum Keccak-256 (observed)', () => {
  const provider = createWeb3Provider({}); // local mode
  const res = provider.keccak('abc');
  assert.equal(res.approximate, true);
  // SHA3-256("abc") (NIST), different from Ethereum Keccak-256("abc").
  const sha3_256_abc = '3a985da74fe225b2045c172d6bd390bd855f086e3e9d525b46bfe24511431532';
  const ethereum_keccak_abc = '4e03657aea45a94fc7d47ba826c8d667c0d1e6e33a64a036ec44f58fa12d6c45';
  assert.equal(res.hex, '0x' + sha3_256_abc);
  assert.notEqual(res.hex, '0x' + ethereum_keccak_abc);
});

test('AI mock provider is deterministic for configured mock; live provider is config/network dependent (no network calls)', () => {
  const mock = createAiProvider({ ASTRIXA_AI_MOCK_GENERATE: 'fixed', ASTRIXA_AI_MOCK_CLASSIFY: 'negative' });
  assert.equal(mock.generate('a').toString('utf8'), 'fixed');
  assert.equal(mock.generate('b').toString('utf8'), 'fixed');
  assert.equal(mock.classify('anything').toString('utf8'), 'negative');
  assert.equal(mock.embed('x').toString('utf8'), mock.embed('y').toString('utf8'));

  const liveShape = createAiProvider({ ASTRIXA_AI_API_KEY: 'test-key', ASTRIXA_AI_BASE_URL: 'http://127.0.0.1:9', ASTRIXA_AI_TIMEOUT_MS: '1' });
  assert.equal(liveShape.mode, 'live');
  assert.equal(liveShape.needsNetwork, true);
  // Do not call live methods (would attempt network/curl). Classification is provider/network dependent.
});

test('web3 local provider is deterministic/config-dependent; live mode is network dependent (no network calls)', () => {
  const local = createWeb3Provider({ ASTRIXA_WEB3_MOCK_BALANCE: '42', ASTRIXA_WEB3_MOCK_WALLET: '0xabc' });
  assert.equal(local.mode, 'local');
  assert.equal(local.wallet(), '0xabc');
  assert.equal(local.balance('0xabc'), 42);
  assert.equal(local.sign('m'), local.sign('m'));
  const local2 = createWeb3Provider({ ASTRIXA_WEB3_MOCK_BALANCE: '43' });
  assert.equal(local2.balance('0xabc'), 43); // environment/config dependent

  const live = createWeb3Provider({ ASTRIXA_WEB3_RPC_URL: 'http://127.0.0.1:9' });
  assert.equal(live.mode, 'live');
  assert.equal(live.needsNetwork, true);
  // no live calls
});

test('filesystem operations are state/environment dependent (temp dir only)', () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'astrixa-det-'));
  const file = path.join(tmp, 'x.txt');
  try {
    withSecureContext([secureRt.Capabilities.FS_WRITE, secureRt.Capabilities.FS_READ, secureRt.Capabilities.FS_DELETE], (mem) => {
      const p = writeCString(mem, file, 64);
      const d = writeCString(mem, 'one', 256);
      secureRt.astrixaStdlib.env.fs_write(p, d);
      const out1 = readCString(mem, secureRt.astrixaStdlib.env.fs_read(p));
      assert.equal(out1, 'one');
      const d2 = writeCString(mem, 'two', 256);
      secureRt.astrixaStdlib.env.fs_write(p, d2);
      const out2 = readCString(mem, secureRt.astrixaStdlib.env.fs_read(p));
      assert.equal(out2, 'two'); // same op, different external state => different result
      secureRt.astrixaStdlib.env.fs_delete(p);
      assert.equal(fs.existsSync(file), false);
    });
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});

test('manifest contains determinism observation section (observational, no canonical duplication)', () => {
  assert.equal(manifest.schema, 'astrixa.abi-conformance.v0');
  assert.ok(Array.isArray(manifest.determinism_observations));
  const ids = new Set(manifest.determinism_observations.map((o) => o.id));
  for (const need of ['math-pure', 'time-clock', 'rand-nondeterministic', 'crypto-hash-sha256', 'crypto-keccak-approx', 'ai-provider-dependent', 'fs-state-dependent', 'web3-network-dependent']) {
    assert.ok(ids.has(need), `missing determinism observation ${need}`);
  }
  // must not duplicate canonical builtin declarations
  assert.ok(!('builtins' in manifest));
});
