import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');

function tmp(p) { return path.join(os.tmpdir(), p); }
function write(p, buf) { fs.writeFileSync(p, buf); return p; }

function u32(v){let out=[];let n=v>>>0;while(true){let b=n&0x7f;n>>>=7;if(n!==0){out.push(b|0x80);}else{out.push(b);break;}}return out;}
function s32(v){let out=[];let n=v|0;while(true){let byte=n&0x7f;let sign=byte&0x40;n>>=7;if((n===0&&sign===0)||(n===-1&&sign!==0)){out.push(byte);break;}out.push(byte|0x80);}return out;}
function sec(id,payload){return [id,...u32(payload.length),...payload];}
function vec(items){return [...u32(items.length),...items.flat()];}
function nameBytes(s){const b=[...Buffer.from(s,'utf8')];return [...u32(b.length),...b];}
function wasm(sections){return Uint8Array.from([0,97,115,109,1,0,0,0,...sections.flat()]);}
function funcType(params,results){return [0x60,...vec(params.map(t=>[t])),...vec(results.map(t=>[t]))];}
const I32=0x7f;

function minimalMainWasm() {
  // () -> () export main
  const typeSec = sec(1, vec([funcType([],[])]));
  const funcSec = sec(3, vec([[...u32(0)]]));
  const exportSec = sec(7, vec([[...nameBytes('main'), 0x00, ...u32(0)]]));
  const body = [...vec([]), 0x0b];
  const codeSec = sec(10, vec([[...u32(body.length), ...body]]));
  return Buffer.from(wasm([typeSec, funcSec, exportSec, codeSec]));
}

function v1MarkerPayload() { return [0x41,0x58,0x41,0x42,0x31,1,0,1,0,1,2,0,1,0,6,0]; }
function v1MarkedWasm() {
  return Buffer.from(wasm([sec(0,[...nameBytes('astrixa.abi'),...v1MarkerPayload()])]));
}
function malformedMarkerWasm() {
  return Buffer.from(wasm([sec(0,[...nameBytes('astrixa.abi'),0x41,0x58,0x41,0x42])]));
}
function invalidWasmBytes() { return Buffer.from([0,1,2,3,4,5]); }

const I64 = 0x7e;
function markerPayload({ required = [], optional = [], abiMajor=1, abiMinor=0, flags=1, formatMajor=1, formatMinor=0, badMagic=false } = {}) {
  const p = [];
  p.push(...(badMagic ? [0,1,2,3,4] : [0x41,0x58,0x41,0x42,0x31]));
  p.push(formatMajor & 0xff, formatMinor & 0xff, abiMajor & 0xff, abiMinor & 0xff, flags & 0xff, required.length & 0xff, optional.length & 0xff);
  for (const [id,minMinor] of required) { p.push(id & 0xff, minMinor & 0xff); }
  for (const [id,minMinor] of optional) { p.push(id & 0xff, minMinor & 0xff); }
  return p;
}
function markerSection(payloadBytes) { return sec(0,[...nameBytes('astrixa.abi'), ...payloadBytes]); }
function markerOnlyModule(payloadBytes) { return Buffer.from(wasm([markerSection(payloadBytes)])); }
function dupMarkerWasm() {
  return Buffer.from(wasm([markerSection(v1MarkerPayload()), markerSection(v1MarkerPayload())]));
}
function moduleWithI64FuncType() {
  const typeSec = sec(1, vec([funcType([I64],[I64]), funcType([],[])]));
  const funcSec = sec(3, vec([[...u32(1)]]));
  const exportSec = sec(7, vec([[...nameBytes('main'), 0x00, ...u32(0)]]));
  const body = [...vec([]), 0x0b];
  const codeSec = sec(10, vec([[...u32(body.length), ...body]]));
  return Buffer.from(wasm([typeSec, funcSec, exportSec, codeSec]));
}
function moduleWithI64Global() {
  const typeSec = sec(1, vec([funcType([],[])]));
  const funcSec = sec(3, vec([[...u32(0)]]));
  const exportSec = sec(7, vec([[...nameBytes('main'), 0x00, ...u32(0)]]));
  // global section: 1 global, valtype i64, mut=0, init i64.const 0 end
  const globalSec = sec(6, vec([[I64, 0x00, 0x42, 0x00, 0x0b]]));
  const body = [...vec([]), 0x0b];
  const codeSec = sec(10, vec([[...u32(body.length), ...body]]));
  return Buffer.from(wasm([typeSec, funcSec, exportSec, globalSec, codeSec]));
}
function moduleWithI64Local() {
  const typeSec = sec(1, vec([funcType([],[])]));
  const funcSec = sec(3, vec([[...u32(0)]]));
  const exportSec = sec(7, vec([[...nameBytes('main'), 0x00, ...u32(0)]]));
  const body = [...vec([[...u32(1), I64]]), 0x0b]; // 1 local decl of i64
  const codeSec = sec(10, vec([[...u32(body.length), ...body]]));
  return Buffer.from(wasm([typeSec, funcSec, exportSec, codeSec]));
}
function moduleWithUnusedI64Type() {
  // type 0 is i64->i64 but never referenced by imports/funcs
  const typeSec = sec(1, vec([funcType([I64],[I64])]));
  return Buffer.from(wasm([typeSec]));
}
function moduleImportEnvLogI32() {
  // import env.log (i32)->() ; valid v0 shape
  const typeSec = sec(1, vec([funcType([I32],[]), funcType([],[])]));
  const importSec = sec(2, vec([[...nameBytes('env'), ...nameBytes('log'), 0x00, ...u32(0)]]));
  const funcSec = sec(3, vec([[...u32(1)]]));
  const exportSec = sec(7, vec([[...nameBytes('main'), 0x00, ...u32(1)]]));
  const body = [...vec([]), 0x0b];
  const codeSec = sec(10, vec([[...u32(body.length), ...body]]));
  return Buffer.from(wasm([typeSec, importSec, funcSec, exportSec, codeSec]));
}
function moduleImportUnknownNs() {
  const typeSec = sec(1, vec([funcType([],[])]));
  const importSec = sec(2, vec([[...nameBytes('foo'), ...nameBytes('bar'), 0x00, ...u32(0)]]));
  return Buffer.from(wasm([typeSec, importSec]));
}
function moduleImportAstrixV1() {
  const typeSec = sec(1, vec([funcType([],[])]));
  const importSec = sec(2, vec([[...nameBytes('astrixa:v1'), ...nameBytes('thing'), 0x00, ...u32(0)]]));
  return Buffer.from(wasm([typeSec, importSec]));
}
function moduleV1MarkerWithEnvImport() {
  const typeSec = sec(1, vec([funcType([I32],[])]));
  const importSec = sec(2, vec([[...nameBytes('env'), ...nameBytes('log'), 0x00, ...u32(0)]]));
  return Buffer.from(wasm([markerSection(v1MarkerPayload()), typeSec, importSec]));
}
function moduleMarkerlessExternalI64Carrier() {
  const typeSec = sec(1, vec([funcType([I64],[])]));
  const importSec = sec(2, vec([[...nameBytes('env'), ...nameBytes('take_i64'), 0x00, ...u32(0)]]));
  return Buffer.from(wasm([typeSec, importSec]));
}

function runNodeWithInstantiateLog(args, env={}) {
  const log = tmp(`ax_inst_${Date.now()}_${Math.random().toString(16).slice(2)}.log`);
  try { fs.unlinkSync(log); } catch {}
  const r = spawnSync(process.execPath, ['--require', path.join(root,'runtime/tests/_instantiate_hook.cjs'), ...args], {
    cwd: root, encoding: 'utf8', env: { ...process.env, ...env, ASTRIXA_TEST_INSTANTIATE_LOG: log }
  });
  let count = 0;
  try { count = fs.readFileSync(log,'utf8').split('\n').filter(Boolean).length; } catch {}
  try { fs.unlinkSync(log); } catch {}
  return { ...r, instantiateCount: count };
}


function runNode(args, env={}) {
  return spawnSync(process.execPath, args, { cwd: root, encoding: 'utf8', env: { ...process.env, ...env } });
}

function assertNoInstantiate(msg) {
  assert.doesNotMatch(msg, /Error while instantiating|WebAssembly\.instantiate|CompileError|LinkError/);
}

test('valid ABI v0 wasm is accepted by run.js (pre-instantiation validation passes)', () => {
  const p = write(tmp('ax_v0_main.wasm'), minimalMainWasm());
  const r = runNode([path.join(root,'runtime/run.js'), p]);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(r.stdout + r.stderr, /Program completed/);
});

test('valid ABI v0 wasm is accepted by run_secure.js', () => {
  const p = write(tmp('ax_v0_main_secure.wasm'), minimalMainWasm());
  const r = runNode([path.join(root,'runtime/run_secure.js'), p]);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(r.stdout + r.stderr, /Program completed/);
});

test('invalid WASM is rejected before instantiation by run.js', () => {
  const p = write(tmp('ax_invalid.wasm'), invalidWasmBytes());
  const r = runNode([path.join(root,'runtime/run.js'), p]);
  assert.notEqual(r.status, 0);
  const out = r.stdout + r.stderr;
  assert.match(out, /ABI validation failed/);
  assertNoInstantiate(out);
});

test('malformed ABI marker is rejected before instantiation by run.js', () => {
  const p = write(tmp('ax_bad_marker.wasm'), malformedMarkerWasm());
  const r = runNode([path.join(root,'runtime/run.js'), p]);
  assert.notEqual(r.status, 0);
  const out = r.stdout + r.stderr;
  assert.match(out, /ABI validation failed/);
  assertNoInstantiate(out);
});

test('ABI v1 minimal profile is rejected as unsupported runtime profile by run.js', () => {
  const p = write(tmp('ax_v1_marker.wasm'), v1MarkedWasm());
  const r = runNode([path.join(root,'runtime/run.js'), p]);
  assert.notEqual(r.status, 0);
  const out = r.stdout + r.stderr;
  assert.match(out, /ABI validation failed/);
  assert.match(out, /unsupported|u64_i64_slice_v1_minimal/i);
  assertNoInstantiate(out);
});

test('ABI v1 minimal profile is rejected as unsupported runtime profile by run_secure.js', () => {
  const p = write(tmp('ax_v1_marker_secure.wasm'), v1MarkedWasm());
  const r = runNode([path.join(root,'runtime/run_secure.js'), p]);
  assert.notEqual(r.status, 0);
  const out = r.stdout + r.stderr;
  assert.match(out, /ABI validation failed/);
  assert.match(out, /unsupported/i);
  assertNoInstantiate(out);
});

test('contract runner rejects ABI v1 module before instantiation (v0-only)', () => {
  const p = write(tmp('ax_v1_contract.wasm'), v1MarkedWasm());
  const r = runNode([path.join(root,'runtime/run_contract.js'), p, 'main']);
  assert.notEqual(r.status, 0);
  const out = r.stdout + r.stderr;
  assert.match(out, /ABI v1 modules are not supported by the contract runner|unsupported-abi-version|ABI validation/i);
  assertNoInstantiate(out);
});

test('contract runner rejects malformed marker before instantiation', () => {
  const p = write(tmp('ax_bad_marker_contract.wasm'), malformedMarkerWasm());
  const r = runNode([path.join(root,'runtime/run_contract.js'), p, 'main']);
  assert.notEqual(r.status, 0);
  const out = r.stdout + r.stderr;
  assert.match(out, /ABI validation failed|Malformed astrixa\.abi marker|invalid-abi-data/i);
  assertNoInstantiate(out);
});

test('.wat input is assembled and inspected before execution (run.js accepts valid v0 wat)', () => {
  const wat = `(module (func (export "main") (result i32) i32.const 0))`;
  const p = write(tmp('ax_v0_main.wat'), wat);
  const r = runNode([path.join(root,'runtime/run.js'), p]);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(r.stdout + r.stderr, /Program completed/);
});

test('.wat malformed/invalid input is rejected before instantiation and does not create .wasm artifact (run_secure.js)', () => {
  const p = write(tmp('ax_bad.wat'), '(module (func bad))');
  const wasmOut = p.replace(/\.wat$/, '.wasm');
  try { fs.unlinkSync(wasmOut); } catch {}
  const r = runNode([path.join(root,'runtime/run_secure.js'), p]);
  assert.notEqual(r.status, 0);
  const out = r.stdout + r.stderr;
  assert.doesNotMatch(out, /Program completed/);
  assert.equal(fs.existsSync(wasmOut), false);
});

test('valid .wat creates .wasm only after validation/assembly path succeeds (run.js)', () => {
  const p = write(tmp('ax_v0_main_artifact.wat'), `(module (func (export "main") (result i32) i32.const 0))`);
  const wasmOut = p.replace(/\.wat$/, '.wasm');
  try { fs.unlinkSync(wasmOut); } catch {}
  const r = runNode([path.join(root,'runtime/run.js'), p]);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.equal(fs.existsSync(wasmOut), true);
});

test('contract runner validates .wat before instantiation and runs valid v0 contract wat', () => {
  const wat = `(module (memory (export "memory") 1) (func (export "__alloc") (param i32) (result i32) i32.const 0) (func (export "main") (param i32 i32 i32 i32 i32 i32 i32 i32) (result i32) i32.const 7))`;
  const p = write(tmp('ax_contract_main.wat'), wat);
  // need abi? method main, no abi => wasmName becomes main (or contract__main) but we pass main
  const r = runNode([path.join(root,'runtime/run_contract.js'), p, 'main', '[]', '--state', tmp('ax_contract_state.json')]);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  const out = JSON.parse(r.stdout.trim());
  assert.equal(out.ok, true);
  assert.equal(out.result, 7);
});

test('markerless module with internal i64 function type is rejected before instantiation', () => {
  const p = write(tmp('ax_i64_functype.wasm'), moduleWithI64FuncType());
  const r = runNodeWithInstantiateLog([path.join(root,'runtime/run.js'), p]);
  assert.notEqual(r.status, 0);
  const out = r.stdout + r.stderr;
  assert.match(out, /ABI validation failed|internal i64 type surface outside ABI v0/);
  assert.equal(r.instantiateCount, 0);
  assertNoInstantiate(out);
});

test('markerless module with internal i64 global is rejected before instantiation', () => {
  const p = write(tmp('ax_i64_global.wasm'), moduleWithI64Global());
  const r = runNodeWithInstantiateLog([path.join(root,'runtime/run_secure.js'), p]);
  assert.notEqual(r.status, 0);
  const out = r.stdout + r.stderr;
  assert.match(out, /ABI validation failed|internal i64 type surface outside ABI v0/);
  assert.equal(r.instantiateCount, 0);
});

test('markerless module with internal i64 local declaration is rejected before instantiation', () => {
  const p = write(tmp('ax_i64_local.wasm'), moduleWithI64Local());
  const r = runNodeWithInstantiateLog([path.join(root,'runtime/run.js'), p]);
  assert.notEqual(r.status, 0);
  const out = r.stdout + r.stderr;
  assert.match(out, /ABI validation failed|internal i64 type surface outside ABI v0/);
  assert.equal(r.instantiateCount, 0);
});

test('markerless module with unused i64 type-section entry is rejected before instantiation', () => {
  const p = write(tmp('ax_i64_unused_type.wasm'), moduleWithUnusedI64Type());
  const r = runNodeWithInstantiateLog([path.join(root,'runtime/run.js'), p]);
  assert.notEqual(r.status, 0);
  const out = r.stdout + r.stderr;
  assert.match(out, /ABI validation failed|internal i64 type surface outside ABI v0/);
  assert.equal(r.instantiateCount, 0);
});

test('duplicate astrixa.abi custom sections are rejected before instantiation', () => {
  const p = write(tmp('ax_dup_marker.wasm'), dupMarkerWasm());
  const r = runNodeWithInstantiateLog([path.join(root,'runtime/run.js'), p]);
  assert.notEqual(r.status, 0);
  const out = r.stdout + r.stderr;
  assert.match(out, /Multiple astrixa\.abi marker sections|ABI validation failed/);
  assert.equal(r.instantiateCount, 0);
});

test('unknown required feature ID is rejected before instantiation', () => {
  // required [1,6,99] unknown required 99
  const p = write(tmp('ax_unknown_req.wasm'), markerOnlyModule(markerPayload({ required: [[1,0],[6,0],[99,0]], optional: [] })));
  const r = runNodeWithInstantiateLog([path.join(root,'runtime/run.js'), p]);
  assert.notEqual(r.status, 0);
  const out = r.stdout + r.stderr;
  assert.match(out, /Unsupported ABI v1 required feature 99|ABI validation failed/);
  assert.equal(r.instantiateCount, 0);
});

test('unknown optional feature IDs do not enable behavior and do not trigger unknown-required rejection (profile gate rejects)', () => {
  // required [1,6] known, optional [99] unknown optional. Policy: ignore for compatibility/must not enable behavior.
  // This runtime supports only minimal profile [1,6],[] so module is rejected as unsupported profile (not unknown required).
  const p = write(tmp('ax_unknown_opt.wasm'), markerOnlyModule(markerPayload({ required: [[1,0],[6,0]], optional: [[99,0]] })));
  const r = runNodeWithInstantiateLog([path.join(root,'runtime/run.js'), p]);
  assert.notEqual(r.status, 0);
  const out = r.stdout + r.stderr;
  assert.doesNotMatch(out, /Unsupported ABI v1 required feature/);
  assert.match(out, /Unsupported ABI v1 marker profile|unsupported/i);
  assert.equal(r.instantiateCount, 0);
});

test('unknown import namespace is rejected before instantiation (markerless)', () => {
  const p = write(tmp('ax_unknown_ns.wasm'), moduleImportUnknownNs());
  const r = runNodeWithInstantiateLog([path.join(root,'runtime/run.js'), p]);
  assert.notEqual(r.status, 0);
  const out = r.stdout + r.stderr;
  assert.match(out, /Unsupported import namespace 'foo'|ABI validation failed/);
  assert.equal(r.instantiateCount, 0);
});

test('astrixa:v1 import without valid ABI v1 marker is rejected before instantiation', () => {
  const p = write(tmp('ax_v1_ns_no_marker.wasm'), moduleImportAstrixV1());
  const r = runNodeWithInstantiateLog([path.join(root,'runtime/run_secure.js'), p]);
  assert.notEqual(r.status, 0);
  const out = r.stdout + r.stderr;
  assert.match(out, /astrixa:v1|ABI validation failed/);
  assert.equal(r.instantiateCount, 0);
});

test('ABI v1-marked module importing legacy env.* is rejected before instantiation', () => {
  const p = write(tmp('ax_v1_env_import.wasm'), moduleV1MarkerWithEnvImport());
  const r = runNodeWithInstantiateLog([path.join(root,'runtime/run.js'), p]);
  assert.notEqual(r.status, 0);
  const out = r.stdout + r.stderr;
  assert.match(out, /legacy env imports are not authorized|ABI validation failed/);
  assert.equal(r.instantiateCount, 0);
});

test('contract runner rejects markerless module exposing external i64 ABI carrier before instantiation', () => {
  const p = write(tmp('ax_contract_i64_carrier.wasm'), moduleMarkerlessExternalI64Carrier());
  const r = runNodeWithInstantiateLog([path.join(root,'runtime/run_contract.js'), p, 'main']);
  assert.notEqual(r.status, 0);
  const out = r.stdout + r.stderr;
  assert.match(out, /ABI validation failed|externally visible i64 ABI carrier/i);
  assert.equal(r.instantiateCount, 0);
});

test('secure runtime accepts a valid ABI v0 WAT module', () => {
  const wat = `(module (func (export "main") (result i32) i32.const 0))`;
  const p = write(tmp('ax_v0_secure_ok.wat'), wat);
  const r = runNodeWithInstantiateLog([path.join(root,'runtime/run_secure.js'), p]);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(r.stdout + r.stderr, /Program completed/);
  assert.ok(r.instantiateCount >= 1); // reaches instantiation (exact count may include toolchain internals)
});

test('valid supported module reaches instantiation (instrumentation proof)', () => {
  const p = write(tmp('ax_v0_inst_probe.wasm'), minimalMainWasm());
  const r = runNodeWithInstantiateLog([path.join(root,'runtime/run.js'), p]);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.equal(r.instantiateCount, 1);
});

test('invalid WASM never reaches instantiation (instrumentation proof)', () => {
  const p = write(tmp('ax_invalid_inst_probe.wasm'), invalidWasmBytes());
  const r = runNodeWithInstantiateLog([path.join(root,'runtime/run.js'), p]);
  assert.notEqual(r.status, 0);
  assert.equal(r.instantiateCount, 0);
});

test('malformed marker never reaches instantiation (instrumentation proof)', () => {
  const p = write(tmp('ax_badmarker_inst_probe.wasm'), malformedMarkerWasm());
  const r = runNodeWithInstantiateLog([path.join(root,'runtime/run.js'), p]);
  assert.notEqual(r.status, 0);
  assert.equal(r.instantiateCount, 0);
});

test('unsupported ABI v1 profile never reaches instantiation (instrumentation proof)', () => {
  const p = write(tmp('ax_v1_inst_probe.wasm'), v1MarkedWasm());
  const r = runNodeWithInstantiateLog([path.join(root,'runtime/run.js'), p]);
  assert.notEqual(r.status, 0);
  assert.equal(r.instantiateCount, 0);
});

test('contract-runner ABI v1 module never reaches instantiation (instrumentation proof)', () => {
  const p = write(tmp('ax_v1_contract_inst_probe.wasm'), v1MarkedWasm());
  const r = runNodeWithInstantiateLog([path.join(root,'runtime/run_contract.js'), p, 'main']);
  assert.notEqual(r.status, 0);
  assert.equal(r.instantiateCount, 0);
});
