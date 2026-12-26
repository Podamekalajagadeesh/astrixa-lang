import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const root = path.resolve(path.dirname(new URL(import.meta.url).pathname), '../..');
const secure = require(path.join(root, 'runtime/run_secure.js'));
const manifest = JSON.parse(fs.readFileSync(path.join(root, 'spec/abi-conformance.v0.json'), 'utf8'));

const { astrixaStdlib, SecurityContext, Capabilities, DEFAULT_CAPABILITIES, SecurityError } = secure;
const env = astrixaStdlib.env;

function withContext(capabilities, fn) {
  const prevCtx = new SecurityContext([]); // placeholder to detect restoration not needed
  secure.__setSecurityContext(new SecurityContext(capabilities));
  const mem = new WebAssembly.Memory({ initial: 1 });
  secure.__setMemoryInstance(mem);
  // Safe inert providers: if a gate is broken these throw, making the failure explicit
  // and preventing any real network/provider behavior.
  secure.__setAiProvider({
    generate() { throw new Error('AI provider should not be called when capability is denied'); },
    embed() { throw new Error('AI provider should not be called when capability is denied'); },
    classify() { throw new Error('AI provider should not be called when capability is denied'); },
  });
  secure.__setWeb3Provider({
    wallet() { throw new Error('web3 provider should not be called when capability is denied'); },
    sign() { throw new Error('web3 provider should not be called when capability is denied'); },
    verify() { throw new Error('web3 provider should not be called when capability is denied'); },
    keccak() { throw new Error('web3 provider should not be called when capability is denied'); },
    balance() { throw new Error('web3 provider should not be called when capability is denied'); },
    send() { throw new Error('web3 provider should not be called when capability is denied'); },
  });
  try {
    return fn(mem);
  } finally {
    // Reset to default-ish empty state to avoid cross-test leakage.
    secure.__setSecurityContext(new SecurityContext(DEFAULT_CAPABILITIES));
    secure.__setMemoryInstance(new WebAssembly.Memory({ initial: 1 }));
    secure.__setAiProvider(null);
    secure.__setWeb3Provider(null);
  }
}

function writeCString(mem, str, offset = 128) {
  const bytes = Buffer.from(String(str), 'utf8');
  const view = new Uint8Array(mem.buffer);
  view.set(bytes, offset);
  view[offset + bytes.length] = 0;
  return { ptr: offset, len: bytes.length };
}

function readCString(mem, ptr) {
  const bytes = new Uint8Array(mem.buffer);
  let end = ptr;
  while (end < bytes.length && bytes[end] !== 0) end++;
  return Buffer.from(bytes.subarray(ptr, end)).toString('utf8');
}

function expectDenied(fn, capability) {
  let err = null;
  try { fn(); } catch (e) { err = e; }
  assert.ok(err, 'expected denial');
  assert.equal(err.name, 'SecurityError');
  assert.equal(err.code, 'CAPABILITY_DENIED');
  assert.match(err.message, new RegExp(capability.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')));
  return err;
}

test('default secure capabilities are deny-by-default except io.print', () => {
  assert.deepEqual([...DEFAULT_CAPABILITIES], [Capabilities.IO_PRINT]);
  const ctx = new SecurityContext(DEFAULT_CAPABILITIES);
  assert.equal(ctx.has(Capabilities.IO_PRINT), true);
  for (const cap of [Capabilities.IO_INPUT, Capabilities.FS_READ, Capabilities.FS_WRITE, Capabilities.FS_DELETE, Capabilities.NET_HTTP, Capabilities.PROCESS_EXIT, Capabilities.WEB3]) {
    assert.equal(ctx.has(cap), false, `default should deny ${cap}`);
  }
});

test('fs.read denied without fs.read and allowed with fs.read (temp dir only)', () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'astrixa-cap-'));
  const file = path.join(tmp, 'hello.txt');
  fs.writeFileSync(file, 'hello-astrixa', 'utf8');
  try {
    withContext([], (mem) => {
      const { ptr } = writeCString(mem, file);
      expectDenied(() => env.fs_read(ptr), Capabilities.FS_READ);
    });
    withContext([Capabilities.FS_READ], (mem) => {
      const { ptr } = writeCString(mem, file);
      const outPtr = env.fs_read(ptr);
      assert.equal(typeof outPtr, 'number');
      assert.equal(readCString(mem, outPtr), 'hello-astrixa');
    });
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});

test('fs.write denied without fs.write and allowed with fs.write (temp dir only)', () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'astrixa-cap-'));
  const file = path.join(tmp, 'out.txt');
  try {
    withContext([], (mem) => {
      const p = writeCString(mem, file, 64);
      const d = writeCString(mem, 'data', 256);
      expectDenied(() => env.fs_write(p.ptr, d.ptr), Capabilities.FS_WRITE);
      assert.equal(fs.existsSync(file), false);
    });
    withContext([Capabilities.FS_WRITE], (mem) => {
      const p = writeCString(mem, file, 64);
      const d = writeCString(mem, 'data', 256);
      const rc = env.fs_write(p.ptr, d.ptr);
      assert.equal(rc, 0);
      assert.equal(fs.readFileSync(file, 'utf8'), 'data');
    });
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});

test('fs.delete denied without fs.delete and allowed with fs.delete (temp dir only)', () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'astrixa-cap-'));
  const file = path.join(tmp, 'gone.txt');
  fs.writeFileSync(file, 'bye', 'utf8');
  try {
    withContext([], (mem) => {
      const { ptr } = writeCString(mem, file);
      expectDenied(() => env.fs_delete(ptr), Capabilities.FS_DELETE);
      assert.equal(fs.existsSync(file), true);
    });
    withContext([Capabilities.FS_DELETE], (mem) => {
      const { ptr } = writeCString(mem, file);
      const rc = env.fs_delete(ptr);
      assert.equal(rc, 0);
      assert.equal(fs.existsSync(file), false);
    });
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});

test('fs path traversal is not explicitly blocked by secure runtime (observed gap)', () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'astrixa-cap-'));
  const root = path.join(tmp, 'root');
  fs.mkdirSync(root);
  const outside = path.join(tmp, 'outside.txt');
  fs.writeFileSync(outside, 'outside', 'utf8');
  const traversal = path.join(root, '..', 'outside.txt');
  try {
    // This documents actual behavior: capability is enforced, but path is not sandboxed.
    withContext([Capabilities.FS_READ], (mem) => {
      const { ptr } = writeCString(mem, traversal);
      const outPtr = env.fs_read(ptr);
      assert.equal(readCString(mem, outPtr), 'outside');
    });
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});

test('process.exit is capability-gated (no actual process termination)', () => {
  withContext([], () => {
    expectDenied(() => env.exit(0), Capabilities.PROCESS_EXIT);
  });
  // We intentionally do NOT call the allowed path because it would terminate the test process.
  const src = fs.readFileSync(path.join(root, 'runtime/run_secure.js'), 'utf8');
  assert.match(src, /exit:\s*\(code\)\s*=>\s*\{[\s\S]*?securityContext\.require\(Capabilities\.PROCESS_EXIT\);/);
});

test('io.print/println enforce io.print; io.input enforces io.input (default allows print, denies input)', () => {
  const out = [];
  const origOut = process.stdout.write.bind(process.stdout);
  const origLog = console.log.bind(console.log);
  const origWarn = console.warn.bind(console.warn);
  process.stdout.write = (s) => { out.push(String(s)); return true; };
  console.log = (...args) => { out.push(args.join(' ') + '\n'); };
  console.warn = (...args) => { out.push(args.join(' ') + '\n'); };
  try {
    withContext([], (mem) => {
      const { ptr } = writeCString(mem, 'hi');
      expectDenied(() => env.print_text(ptr), Capabilities.IO_PRINT);
      expectDenied(() => env.println_text(ptr), Capabilities.IO_PRINT);
      expectDenied(() => env.print_int(7), Capabilities.IO_PRINT);
      expectDenied(() => env.println_int(7), Capabilities.IO_PRINT);
      expectDenied(() => env.input(), Capabilities.IO_INPUT);
    });

    withContext(DEFAULT_CAPABILITIES, (mem) => {
      const { ptr } = writeCString(mem, 'ok');
      env.print_text(ptr);
      env.print_int(42);
      expectDenied(() => env.input(), Capabilities.IO_INPUT);
    });
  } finally {
    process.stdout.write = origOut;
    console.log = origLog;
    console.warn = origWarn;
  }
  assert.ok(out.some((s) => s.includes('ok')));
  assert.ok(out.some((s) => s.includes('42')));
});

test('AI builtins do not check capabilities directly (observed ungated path) but do not make real network when using inert provider', () => {
  const src = fs.readFileSync(path.join(root, 'runtime/run_secure.js'), 'utf8');
  // Confirm there is no direct capability require in ai_* builtins (observational).
  const aiGenerateBlock = src.match(/ai_generate:\s*\(promptPtr\)\s*=>\s*\{[\s\S]*?\n\s*\},\n\s*\n\s*\/\*\*[\s\S]*?ai_embed/s);
  assert.ok(aiGenerateBlock, 'could not locate ai_generate block');
  assert.equal(/securityContext\.require/.test(aiGenerateBlock[0]), false);

  withContext([], (mem) => {
    const { ptr } = writeCString(mem, 'hello');
    // No capability error; actual call goes to injected inert provider and throws our sentinel.
    assert.throws(() => env.ai_generate(ptr), /AI provider should not be called/);
    assert.throws(() => env.ai_embed(ptr), /AI provider should not be called/);
    assert.throws(() => env.ai_classify(ptr), /AI provider should not be called/);
  });
});

test('AI live network gate exists in provider authorizer (net.http) but builtins do not invoke it directly', () => {
  // buildAiProvider wires a net.http check through the authorizer callback.
  const calls = [];
  secure.__setSecurityContext(new SecurityContext([]));
  const provider = secure.buildAiProvider();
  // We cannot trigger network without provider internals; assert the authorizer wiring by
  // reading source and manifest-declared behavior.
  const src = fs.readFileSync(path.join(root, 'runtime/run_secure.js'), 'utf8');
  assert.match(src, /function buildAiProvider\([\s\S]*?securityContext\.require\(Capabilities\.NET_HTTP\);/);
  // Builtins do not pass through this gate directly (they call provider methods).
  assert.match(src, /ai_generate:[\s\S]*?aiProvider\.generate\(prompt\);/);
  assert.ok(provider && typeof provider.generate === 'function');
});

test('web3 builtins enforce web3 capability and do not invoke provider when denied', () => {
  withContext([], (mem) => {
    const { ptr } = writeCString(mem, '0xabc');
    expectDenied(() => env.web3_wallet(), Capabilities.WEB3);
    expectDenied(() => env.web3_sign(ptr), Capabilities.WEB3);
    expectDenied(() => env.web3_verify(ptr, ptr), Capabilities.WEB3);
    expectDenied(() => env.web3_keccak(ptr), Capabilities.WEB3);
    expectDenied(() => env.web3_balance(ptr), Capabilities.WEB3);
    expectDenied(() => env.web3_send(ptr), Capabilities.WEB3);
  });
});

test('web3 live network gate exists in provider authorizer (net.http)', () => {
  const src = fs.readFileSync(path.join(root, 'runtime/run_secure.js'), 'utf8');
  assert.match(src, /function buildWeb3Provider\([\s\S]*?securityContext\.require\(Capabilities\.NET_HTTP\);/);
});

test('rand/time/sleep are ungated (observed; metadata drift)', () => {
  withContext([], (mem) => {
    // No capability context required.
    const r = env.rand(10);
    assert.equal(typeof r, 'number');
    assert.ok(r >= 0 && r < 10);
    const t = env.time();
    assert.equal(typeof t, 'number');
    // sleep is a no-op warning; should not throw or require capability.
    assert.doesNotThrow(() => env.sleep(1));
  });
  const src = fs.readFileSync(path.join(root, 'runtime/run_secure.js'), 'utf8');
  const timeBlock = src.match(/time:\s*\(\)\s*=>[\s\S]*?sleep:\s*\(ms\)\s*=>\s*\{[\s\S]*?\n\s*\},/);
  assert.ok(timeBlock);
  assert.equal(/securityContext\.require/.test(timeBlock[0]), false);
  const randBlock = src.match(/rand:\s*\(max\)\s*=>[\s\S]*?,\n\s*\n\s*\/\/ ==========================================/);
  assert.ok(randBlock);
  assert.equal(/securityContext\.require/.test(randBlock[0]), false);
});

test('hash/keccak/sha256 are ungated (observed)', () => {
  withContext([], (mem) => {
    const { ptr } = writeCString(mem, 'abc');
    const h1 = env.hash(ptr);
    const h2 = env.sha256(ptr);
    const h3 = env.keccak(ptr);
    assert.equal(typeof h1, 'number');
    assert.equal(typeof h2, 'number');
    assert.equal(typeof h3, 'number');
  });
});

test('manifest secure profile metadata matches observed gates where tested', () => {
  const secureRt = manifest.runtimes.find((r) => r.id === 'node-secure');
  assert.ok(secureRt);
  const bySym = new Map(secureRt.observed_env_imports.map((i) => [i.symbol, i]));
  const byWasm = new Map(secureRt.observed_env_imports.map((i) => [i.wasm_import_name || i.symbol, i]));

  // Observed Phase 4: actual capability gate present in secure runtime.
  for (const n of ['fs_read', 'fs_write', 'fs_delete', 'input', 'print_text', 'println_text', 'print_int', 'println_int', 'exit']) {
    const e = byWasm.get(n) || bySym.get(n);
    assert.ok(e, `missing manifest entry ${n}`);
    if (e.actual_enforcement) assert.equal(e.actual_enforcement, 'enforced');
  }
  for (const n of ['web3_wallet','web3_sign','web3_verify','web3_keccak','web3_balance','web3_send']) {
    const e = byWasm.get(n);
    assert.ok(e);
    if (e.actual_enforcement) assert.equal(e.actual_enforcement, 'enforced');
  }

  // Observed Phase 4 drift: AI builtins have no direct capability check; provider has net.http authorizer.
  for (const n of ['ai_generate','ai_classify','ai_embed']) {
    const e = byWasm.get(n);
    assert.ok(e);
    if (e.actual_enforcement) assert.equal(e.actual_enforcement, 'no-direct-builtin-gate');
  }

  // Observed Phase 4: ungated.
  for (const n of ['rand','time','sleep','hash','sha256','keccak']) {
    const e = byWasm.get(n);
    assert.ok(e);
    if (e.actual_enforcement) assert.equal(e.actual_enforcement, 'ungated');
  }
});
