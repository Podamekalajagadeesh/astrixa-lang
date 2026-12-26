import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const root = path.resolve(path.dirname(new URL(import.meta.url).pathname), '../..');
const { inspectWasmBinary, WasmInspectError } = require(path.join(root, 'runtime/wasm_abi_inspector.js'));

function u32(v) {
  let out = [];
  let n = v >>> 0;
  while (true) {
    let byte = n & 0x7f;
    n >>>= 7;
    if (n !== 0) { out.push(byte | 0x80); } else { out.push(byte); break; }
  }
  return out;
}
function s32(v) { // minimal signed leb128 for i32 const
  let out = [];
  let n = v | 0;
  while (true) {
    let byte = n & 0x7f;
    let sign = byte & 0x40;
    n >>= 7;
    if ((n === 0 && sign === 0) || (n === -1 && sign !== 0)) { out.push(byte); break; }
    out.push(byte | 0x80);
  }
  return out;
}
function sec(id, payload) { return [id, ...u32(payload.length), ...payload]; }
function vec(items) { return [...u32(items.length), ...items.flat()]; }
function nameBytes(s) { const b = [...Buffer.from(s, 'utf8')]; return [...u32(b.length), ...b]; }
function wasm(sections) {
  return Uint8Array.from([0, 97, 115, 109, 1, 0, 0, 0, ...sections.flat()]);
}
function funcType(params, results) { return [0x60, ...vec(params.map(t=>[t])), ...vec(results.map(t=>[t]))]; }
const I32=0x7f, I64=0x7e, F32=0x7d;

function minimalModule() {
  return wasm([]);
}

test('valid minimal WASM module', () => {
  const r = inspectWasmBinary(minimalModule());
  assert.equal(r.wasmVersion, 1);
  assert.deepEqual(r.customSections, []);
  assert.deepEqual(r.imports, []);
  assert.deepEqual(r.exports, []);
  assert.equal(r.hasExternalI64Carrier, false);
});

test('valid module with custom sections and multiple custom sections', () => {
  const payload = [1,2,3,4];
  const b = wasm([
    sec(0, [...nameBytes('a'), ...payload]),
    sec(0, [...nameBytes('astrixa.abi'), 0x41,0x58,0x41,0x42,0x31]),
    sec(1, vec([funcType([I32],[I32])])),
  ]);
  const r = inspectWasmBinary(b);
  assert.equal(r.customSections.length, 2);
  assert.equal(r.customSections[0].name, 'a');
  assert.deepEqual(Array.from(r.customSections[0].payload), payload);
  assert.equal(r.customSections[1].name, 'astrixa.abi');
  assert.deepEqual(Array.from(r.customSections[1].payload), [0x41,0x58,0x41,0x42,0x31]);
});

test('imported and exported function signatures; correct index resolution with imported funcs before locals', () => {
  // types: 0 (i32)->i32, 1 (i64)->i64, 2 ()->i32
  const typeSec = sec(1, vec([funcType([I32],[I32]), funcType([I64],[I64]), funcType([],[I32])]));
  // imports: func env.imp0 type0, global env.g type i32 not counted as func
  const importSec = sec(2, vec([
    [...nameBytes('env'), ...nameBytes('imp0'), 0x00, ...u32(0)], // func index 0
    [...nameBytes('env'), ...nameBytes('g'), 0x03, I32, 0x00],     // global (no func index)
    [...nameBytes('env'), ...nameBytes('imp1'), 0x00, ...u32(1)], // func index 1
  ]));
  // function section: local func0 uses type2 => function index 2 overall
  const funcSec = sec(3, vec([[...u32(2)]]));
  // exports: exp_local -> func index 2, exp_imp -> func index 1
  const exportSec = sec(7, vec([
    [...nameBytes('exp_local'), 0x00, ...u32(2)],
    [...nameBytes('exp_imp'), 0x00, ...u32(1)],
  ]));
  const body = [...vec([]), 0x41, ...s32(0), 0x0b]; // ()->i32 returns 0
  const codeSec = sec(10, vec([[...u32(body.length), ...body]]));
  const r = inspectWasmBinary(wasm([typeSec, importSec, funcSec, exportSec, codeSec]));
  assert.equal(r.importedFunctions.length, 2);
  assert.equal(r.importedFunctions[0].functionIndex, 0);
  assert.equal(r.importedFunctions[0].name, 'imp0');
  assert.deepEqual(r.importedFunctions[0].signature, { params:['i32'], results:['i32'] });
  assert.equal(r.importedFunctions[1].functionIndex, 1);
  assert.deepEqual(r.importedFunctions[1].signature, { params:['i64'], results:['i64'] });
  assert.equal(r.definedFunctions.length, 1);
  assert.equal(r.definedFunctions[0].functionIndex, 2);
  const expLocal = r.exports.find(e=>e.name==='exp_local');
  assert.deepEqual(expLocal.signature, { params:[], results:['i32'] });
  const expImp = r.exports.find(e=>e.name==='exp_imp');
  assert.deepEqual(expImp.signature, { params:['i64'], results:['i64'] });
});

test('imported and exported globals', () => {
  const importSec = sec(2, vec([
    [...nameBytes('env'), ...nameBytes('gi'), 0x03, I64, 0x01], // mutable i64 import global
  ]));
  const globalSec = sec(6, vec([
    [I32, 0x00, 0x41, ...s32(7), 0x0b], // const i32
  ]));
  const exportSec = sec(7, vec([
    [...nameBytes('eg'), 0x03, ...u32(1)], // export defined global (index after import)
    [...nameBytes('ig'), 0x03, ...u32(0)],
  ]));
  const r = inspectWasmBinary(wasm([importSec, globalSec, exportSec]));
  assert.equal(r.importedGlobals.length, 1);
  assert.deepEqual(r.importedGlobals[0].globalType, { valType:'i64', mutable:true });
  assert.equal(r.definedGlobals.length, 1);
  assert.deepEqual(r.definedGlobals[0].globalType, { valType:'i32', mutable:false });
  const eg = r.exports.find(e=>e.name==='eg');
  assert.deepEqual(eg.globalType, { valType:'i32', mutable:false });
  const ig = r.exports.find(e=>e.name==='ig');
  assert.deepEqual(ig.globalType, { valType:'i64', mutable:true });
});

test('external i64 params/results/globals are reported as carriers', () => {
  const typeSec = sec(1, vec([funcType([I64],[I32]), funcType([I32],[I64])]));
  const importSec = sec(2, vec([
    [...nameBytes('env'), ...nameBytes('in'), 0x00, ...u32(0)],
    [...nameBytes('env'), ...nameBytes('g'), 0x03, I64, 0x00],
  ]));
  const funcSec = sec(3, vec([[...u32(1)]])); // local func index 1
  const exportSec = sec(7, vec([
    [...nameBytes('outf'), 0x00, ...u32(1)],
    [...nameBytes('ing'), 0x03, ...u32(0)],
  ]));
  const body = [...vec([]), 0x42, 0x00, 0x0b]; // i64.const 0
  const codeSec = sec(10, vec([[...u32(body.length), ...body]]));
  const r = inspectWasmBinary(wasm([typeSec, importSec, funcSec, exportSec, codeSec]));
  assert.equal(r.hasExternalI64Carrier, true);
  const locs = r.externalI64Carriers.map(c=>c.location).sort();
  assert(locs.includes('import_func_param'));
  assert(locs.includes('export_func_result'));
  assert(locs.includes('import_global'));
});

test('internal-only i64 signatures without external carriers are reported separately', () => {
  const typeSec = sec(1, vec([funcType([I64],[I64]), funcType([I32],[I32])]));
  const importSec = sec(2, vec([[...nameBytes('env'), ...nameBytes('imp'), 0x00, ...u32(1)]])); // i32 import
  const funcSec = sec(3, vec([[...u32(0)]])); // defined func uses i64 signature but not exported
  const exportSec2 = sec(7, vec([[...nameBytes('ok'), 0x00, ...u32(0)]]));
  const body = [...vec([]), 0x42, 0x00, 0x0b]; // i64.const 0
  const codeSec = sec(10, vec([[...u32(body.length), ...body]]));
  const r = inspectWasmBinary(wasm([typeSec, importSec, funcSec, exportSec2, codeSec]));
  assert.equal(r.hasExternalI64Carrier, false);
  assert.equal(r.hasInternalI64Signature, true);
  assert.equal(r.internalI64Signatures.length, 1);
  assert.equal(r.internalI64Signatures[0].functionIndex, 1);
  assert.deepEqual(r.internalI64Signatures[0].signature, { params:['i64'], results:['i64'] });
});

test('exported i64 function is external carrier, not internal-only', () => {
  const typeSec = sec(1, vec([funcType([I64],[I64])]));
  const funcSec = sec(3, vec([[...u32(0)]]));
  const exportSec = sec(7, vec([[...nameBytes('f'), 0x00, ...u32(0)]]));
  const body = [...vec([]), 0x20, 0x00, 0x0b]; // local.get 0
  const codeSec = sec(10, vec([[...u32(body.length), ...body]]));
  const r = inspectWasmBinary(wasm([typeSec, funcSec, exportSec, codeSec]));
  assert.equal(r.hasExternalI64Carrier, true);
  assert.equal(r.internalI64Signatures.length, 0);
});

test('invalid type index / invalid function index / invalid export index are rejected', () => {
  const badType = wasm([sec(3, vec([[...u32(9)]]))]); // function refers missing type, but no type section
  assert.throws(() => inspectWasmBinary(badType), WasmInspectError);
  const badExport = wasm([sec(1, vec([funcType([],[])])), sec(7, vec([[...nameBytes('f'), 0x00, ...u32(5)]]))]);
  assert.throws(() => inspectWasmBinary(badExport), WasmInspectError);
  const badImportType = wasm([sec(1, vec([funcType([],[])])), sec(2, vec([[...nameBytes('e'),...nameBytes('f'),0x00,...u32(2)]]))]);
  assert.throws(() => inspectWasmBinary(badImportType), WasmInspectError);
});

test('truncated sections and invalid section lengths are rejected', () => {
  const b = minimalModule();
  const truncated = b.slice(0, b.length - 1);
  // craft section with length larger than remaining
  const badLen = Uint8Array.from([0,97,115,109,1,0,0,0, 1, 0x10, 0x00]); // type section claims 16 bytes
  assert.throws(() => inspectWasmBinary(badLen), WasmInspectError);
  const truncatedPayload = Uint8Array.from([0,97,115,109,1,0,0,0, 0, 0x05, 0x01, 0x61]);
  assert.throws(() => inspectWasmBinary(truncatedPayload), WasmInspectError);
  assert.throws(() => inspectWasmBinary(truncated), WasmInspectError);
});

test('malformed and overlong LEB128 values are rejected', () => {
  // overlong u32 encoding of 0: 0x80 0x00
  const overlong = Uint8Array.from([0,97,115,109,1,0,0,0, 0, 0x80, 0x00]);
  assert.throws(() => inspectWasmBinary(overlong), WasmInspectError);
  // >5 bytes
  const tooLong = Uint8Array.from([0,97,115,109,1,0,0,0, 0, 0x80,0x80,0x80,0x80,0x80,0x00]);
  assert.throws(() => inspectWasmBinary(tooLong), WasmInspectError);
});

test('duplicate or out-of-order non-custom sections are rejected', () => {
  const t = sec(1, vec([funcType([],[])]));
  const dup = wasm([t, t]);
  assert.throws(() => inspectWasmBinary(dup), WasmInspectError);
  const outOfOrder = wasm([sec(3, vec([[...u32(0)]])), sec(1, vec([funcType([],[])]))]); // function before type
  assert.throws(() => inspectWasmBinary(outOfOrder), WasmInspectError);
});

test('unsupported value types or import kinds are rejected', () => {
  // bad valtype in function type
  const badVal = wasm([sec(1, [1, 0x60, 1, 0x99, 0])]); // 1 type, func, 1 param bad valtype
  assert.throws(() => inspectWasmBinary(badVal), WasmInspectError);
  // bad import kind
  const badKind = wasm([sec(2, vec([[...nameBytes('e'),...nameBytes('f'),0x04]]))]);
  assert.throws(() => inspectWasmBinary(badKind), WasmInspectError);
});

test('malformed custom-section names and payload boundaries are rejected', () => {
  // invalid utf8 name
  const badUtf8 = wasm([sec(0, [0x01, 0xff])]);
  assert.throws(() => inspectWasmBinary(badUtf8), (e) => e instanceof WasmInspectError && /WASM validation failed|Malformed UTF-8/.test(e.message));
  // name length exceeds section payload
  const badNameLen = Uint8Array.from([0,97,115,109,1,0,0,0, 0, 0x02, 0x05, 0x61]);
  assert.throws(() => inspectWasmBinary(badNameLen), (e) => e instanceof WasmInspectError && /WASM validation failed|Unexpected end|Section 0 size exceeds/.test(e.message));
});

test('valid DataCount-before-Code ordering is accepted', () => {
  const typeSec = sec(1, vec([funcType([],[])]));
  const funcSec = sec(3, vec([[...u32(0)]]));
  const memSec = sec(5, vec([[0x00, ...u32(1)]]));
  const dataCountSec = sec(12, u32(0)); // before code
  const body = [...vec([]), 0x0b]; // no locals, end
  const codeSec = sec(10, vec([[...u32(body.length), ...body]]));
  const b = wasm([typeSec, funcSec, memSec, dataCountSec, codeSec]);
  const r = inspectWasmBinary(b);
  assert.equal(r.wasmVersion, 1);
  assert.equal(r.hasExternalI64Carrier, false);
});

test('function/code count mismatch is rejected (no trusted result)', () => {
  const typeSec = sec(1, vec([funcType([],[])]));
  const funcSec = sec(3, vec([[...u32(0)]])); // 1 func
  const codeSec = sec(10, vec([])); // 0 bodies
  const bad = wasm([typeSec, funcSec, codeSec]);
  let got;
  assert.throws(() => { got = inspectWasmBinary(bad); }, WasmInspectError);
  assert.equal(got, undefined);
});

test('DataCount/data mismatch is rejected', () => {
  const memSec = sec(5, vec([[0x00, ...u32(1)]]));
  const dataCountSec = sec(12, u32(1)); // says 1
  const dataSec = sec(11, vec([])); // 0 segments
  const bad = wasm([memSec, dataCountSec, dataSec]);
  assert.throws(() => inspectWasmBinary(bad), WasmInspectError);
});

test('internal non-exported i64 global is reported as internal i64 type presence', () => {
  const globalSec = sec(6, vec([[I64, 0x00, 0x42, 0x00, 0x0b]])); // i64.const 0
  const r = inspectWasmBinary(wasm([globalSec]));
  assert.equal(r.hasExternalI64Carrier, false);
  assert.equal(r.hasInternalI64Type, true);
  assert(r.internalI64Observations.some(o => o.location === 'defined_global' && o.globalType.valType === 'i64'));
});

test('internal i64 local in function with i32-only exported signature is reported', () => {
  const typeSec = sec(1, vec([funcType([I32],[I32])]));
  const funcSec = sec(3, vec([[...u32(0)]]));
  const exportSec = sec(7, vec([[...nameBytes('f'), 0x00, ...u32(0)]]));
  const body = [...vec([[...u32(1), I64]]), 0x20, 0x00, 0x0b]; // one i64 local decl; return arg
  const codeSec = sec(10, vec([[...u32(body.length), ...body]]));
  const r = inspectWasmBinary(wasm([typeSec, funcSec, exportSec, codeSec]));
  assert.equal(r.hasExternalI64Carrier, false);
  assert.equal(r.hasInternalI64Type, true);
  assert(r.internalI64Observations.some(o => o.location === 'code_local_decl' && o.valType === 'i64'));
});

test('internal i64 local in non-exported function is reported', () => {
  const typeSec = sec(1, vec([funcType([],[])]));
  const funcSec = sec(3, vec([[...u32(0)]]));
  const body = [...vec([[...u32(2), I64]]), 0x0b]; // two i64 locals
  const codeSec = sec(10, vec([[...u32(body.length), ...body]]));
  const r = inspectWasmBinary(wasm([typeSec, funcSec, codeSec]));
  assert.equal(r.hasExternalI64Carrier, false);
  assert.equal(r.hasInternalI64Type, true);
  const obs = r.internalI64Observations.find(o => o.location === 'code_local_decl');
  assert.ok(obs);
  assert.equal(obs.count, 2);
});

test('unused i64 function type is reported as internal i64 type presence', () => {
  const typeSec = sec(1, vec([funcType([I64],[I64]), funcType([],[])])); // type 0 unused has i64
  const r = inspectWasmBinary(wasm([typeSec]));
  assert.equal(r.hasExternalI64Carrier, false);
  assert.equal(r.hasInternalI64Type, true);
  assert(r.internalI64Observations.some(o => o.location === 'type_section_func_type' && o.typeIndex === 0));
});

test('exported/imported i64 carriers remain separate from internal observations', () => {
  const typeSec = sec(1, vec([funcType([I64],[I64]), funcType([I32],[I32])]));
  const importSec = sec(2, vec([[...nameBytes('env'), ...nameBytes('imp'), 0x00, ...u32(0)]]));
  const funcSec = sec(3, vec([[...u32(1)]]));
  const exportSec = sec(7, vec([[...nameBytes('imp'), 0x00, ...u32(0)], [...nameBytes('f'), 0x00, ...u32(1)]]));
  const body = [...vec([[...u32(1), I64]]), 0x20, 0x00, 0x0b]; // internal local in exported i32-sig func; return arg
  const codeSec = sec(10, vec([[...u32(body.length), ...body]]));
  const r = inspectWasmBinary(wasm([typeSec, importSec, funcSec, exportSec, codeSec]));
  assert.equal(r.hasExternalI64Carrier, true);
  assert(r.externalI64Carriers.some(o => o.location === 'import_func_param'));
  assert(r.externalI64Carriers.some(o => o.location === 'import_func_result'));
  // no export_func carriers for f (i32 signature)
  assert(!r.externalI64Carriers.some(o => o.location === 'export_func_param' && o.name === 'f'));
  assert.equal(r.hasInternalI64Type, true);
  assert(r.internalI64Observations.some(o => o.location === 'code_local_decl'));
});

test('invalid start function index is rejected', () => {
  const typeSec = sec(1, vec([funcType([],[])]));
  const funcSec = sec(3, vec([[...u32(0)]]));
  const body = [...vec([]), 0x0b];
  const codeSec = sec(10, vec([[...u32(body.length), ...body]]));
  const startSec = sec(8, u32(9));
  assert.throws(() => inspectWasmBinary(wasm([typeSec, funcSec, startSec, codeSec])), WasmInspectError);
});

test('invalid table and memory export indices are rejected', () => {
  const badTable = wasm([sec(7, vec([[...nameBytes('t'), 0x01, ...u32(2)]]))]);
  assert.throws(() => inspectWasmBinary(badTable), /Invalid export table index|WASM validation failed/);
  const badMem = wasm([sec(7, vec([[...nameBytes('m'), 0x02, ...u32(1)]]))]);
  assert.throws(() => inspectWasmBinary(badMem), /Invalid export memory index|WASM validation failed/);
});

test('invalid global initializer global.get index is rejected', () => {
  // global.get 5 but no imported globals
  const globalSec = sec(6, vec([[I32, 0x00, 0x23, ...u32(5), 0x0b]]));
  assert.throws(() => inspectWasmBinary(wasm([globalSec])), WasmInspectError);
});

test('signed LEB128 i32/i64 min/max are accepted in init exprs', () => {
  const s64 = (n) => {
    // encode signed LEB128 for 64-bit bigint
    let out = [];
    let v = BigInt(n);
    let more = true;
    while (more) {
      let byte = Number(v & 0x7fn);
      v >>= 7n;
      const signBitSet = (byte & 0x40) !== 0;
      if ((v === 0n && !signBitSet) || (v === -1n && signBitSet)) more = false;
      else byte |= 0x80;
      out.push(byte);
    }
    return out;
  };
  const s32enc = (n) => {
    let out = [];
    let v = BigInt(n);
    let more = true;
    while (more) {
      let byte = Number(v & 0x7fn);
      v >>= 7n;
      const signBitSet = (byte & 0x40) !== 0;
      if ((v === 0n && !signBitSet) || (v === -1n && signBitSet)) more = false;
      else byte |= 0x80;
      out.push(byte);
    }
    return out;
  };
  const globals = sec(6, vec([
    [I32, 0x00, 0x41, ...s32enc(2147483647), 0x0b],
    [I32, 0x00, 0x41, ...s32enc(-2147483648), 0x0b],
    [I64, 0x00, 0x42, ...s64(9223372036854775807n), 0x0b],
    [I64, 0x00, 0x42, ...s64(-9223372036854775808n), 0x0b],
  ]));
  const r = inspectWasmBinary(wasm([globals]));
  assert.equal(r.definedGlobals.length, 4);
});

test('invalid and non-canonical signed LEB128 encodings are rejected', () => {
  // overlong i32.const 0 encoded as 0x80 0x00
  const overlong = wasm([sec(6, vec([[I32, 0x00, 0x41, 0x80, 0x00, 0x0b]]))]);
  assert.throws(() => inspectWasmBinary(overlong), WasmInspectError);
  // invalid/out-of-range i32 (too many bytes / overflow)
  const tooMany = wasm([sec(6, vec([[I32, 0x00, 0x41, 0xFF,0xFF,0xFF,0xFF,0x7F, 0x0b]]))]);
  assert.throws(() => inspectWasmBinary(tooMany), WasmInspectError);
});

test('WebAssembly.Module validation rejection happens before trusted inspection result', () => {
  // bad magic/header but not caught by our header check? make a module with bad body (func/code mismatch) that our old parser would accept but WebAssembly.Module rejects
  const typeSec = sec(1, vec([funcType([],[])]));
  const funcSec = sec(3, vec([[...u32(0)]]));
  const codeSec = sec(10, vec([])); // mismatch
  const bad = wasm([typeSec, funcSec, codeSec]);
  let got;
  assert.throws(() => { got = inspectWasmBinary(bad); }, (e) => e instanceof WasmInspectError && /WASM validation failed|Function\/code section count mismatch/.test(e.message));
  assert.equal(got, undefined);
});

test('compiler-generated fixture is inspectable (ai_transaction_approval.wasm)', () => {
  const bytes = fs.readFileSync(path.join(root, 'examples/ai_transaction_approval.wasm'));
  const r = inspectWasmBinary(bytes);
  assert.equal(r.wasmVersion, 1);
  const names = r.imports.map(i=>`${i.module}.${i.name}`);
  assert(names.includes('env.ai_classify'));
  assert(names.includes('env.print_text'));
  // all imported signatures should be resolved
  for (const imp of r.imports) {
    if (imp.kind === 'func') assert.ok(imp.signature && Array.isArray(imp.signature.params));
  }
  // should not report external i64 carriers in this v0 fixture
  assert.equal(r.hasExternalI64Carrier, false);
});

test('malformed input never returns a partially trusted result (throws only)', () => {
  const badInputs = [
    Uint8Array.from([]),
    Uint8Array.from([0,97,115]),
    Uint8Array.from([1,2,3,4,1,0,0,0]),
    Uint8Array.from([0,97,115,109,2,0,0,0]),
  ];
  for (const bad of badInputs) {
    let got;
    assert.throws(() => { got = inspectWasmBinary(bad); }, WasmInspectError);
    assert.equal(got, undefined);
  }
});
