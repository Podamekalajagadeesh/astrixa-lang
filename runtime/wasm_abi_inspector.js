'use strict';

/**
 * Minimal, dependency-free, fail-closed WASM binary inspector for ABI validation.
 *
 * Scope (structural only): header/version, custom sections (exact payload bytes),
 * type/import/function/export/global sections, imported/exported function signatures,
 * imported/exported global value types, externally visible i64 carriers.
 *
 * Does NOT parse function bodies, does NOT execute WASM, does NOT classify ABI versions.
 */

const WASM_MAGIC = [0x00, 0x61, 0x73, 0x6d]; // \0asm
const WASM_VERSION_V1 = 1;

const SECTION = Object.freeze({
  custom: 0,
  type: 1,
  import: 2,
  function: 3,
  table: 4,
  memory: 5,
  global: 6,
  export: 7,
  start: 8,
  element: 9,
  code: 10,
  data: 11,
  dataCount: 12,
});

// Canonical non-custom section order (WASM spec). DataCount (12) comes before Code (10).
const SECTION_ORDER = new Map([
  [1, 1], [2, 2], [3, 3], [4, 4], [5, 5], [6, 6], [7, 7], [8, 8], [9, 9], [12, 10], [10, 11], [11, 12],
]);

const VALTYPE_NAMES = new Map([
  [0x7f, 'i32'],
  [0x7e, 'i64'],
  [0x7d, 'f32'],
  [0x7c, 'f64'],
  [0x7b, 'v128'],
  [0x70, 'funcref'],
  [0x6f, 'externref'],
]);

class WasmInspectError extends Error {
  constructor(message, details = undefined) {
    super(message);
    this.name = 'WasmInspectError';
    this.code = 'INVALID_WASM';
    if (details !== undefined) this.details = details;
  }
}

function fail(message, details) {
  throw new WasmInspectError(message, details);
}

class Reader {
  constructor(bytes) {
    if (!(bytes instanceof Uint8Array)) {
      fail('WASM input must be a Uint8Array/Buffer');
    }
    this.bytes = bytes;
    this.pos = 0;
    this.len = bytes.length;
  }

  eof() { return this.pos >= this.len; }
  remaining() { return this.len - this.pos; }

  readU8(context) {
    if (this.pos >= this.len) fail(`Unexpected end of WASM while reading ${context}`);
    return this.bytes[this.pos++];
  }

  readBytes(n, context) {
    if (!Number.isInteger(n) || n < 0) fail(`Invalid length while reading ${context}`);
    if (this.pos + n > this.len) fail(`Unexpected end of WASM while reading ${context}`);
    const out = this.bytes.slice(this.pos, this.pos + n);
    this.pos += n;
    return out;
  }

  // Unsigned LEB128, bounded to u32 range (WASM counts/indices/lengths are u32).
  readU32(context) {
    let result = 0;
    let shift = 0;
    for (let byteCount = 0; byteCount < 5; byteCount++) {
      if (this.pos >= this.len) fail(`Unexpected end of WASM while reading ${context}`);
      const byte = this.bytes[this.pos++];
      const low = byte & 0x7f;
      // overflow check for u32
      if (shift === 28) {
        // only low 4 bits may be set (total 32 bits)
        if ((low & 0xf0) !== 0) fail(`LEB128 overflow while reading ${context}`);
        result |= low << shift;
        // overlong for 5th byte: if byteCount==4 then valid terminal only when needed
      } else {
        result |= low << shift;
      }
      if ((byte & 0x80) === 0) {
        // Reject overlong encodings: if there was a continuation before, the
        // encoded value must require the consumed number of bytes.
        const consumed = byteCount + 1;
        if (consumed > 1) {
          // minimal bytes needed for result
          const minBytes = result === 0 ? 1 : Math.floor((Math.log2(result)) / 7) + 1;
          if (consumed > minBytes) fail(`Overlong LEB128 encoding while reading ${context}`);
        }
        return result >>> 0;
      }
      shift += 7;
    }
    fail(`Invalid/overlong LEB128 encoding while reading ${context}`);
  }

  readName(context) {
    const len = this.readU32(`${context} name length`);
    const bytes = this.readBytes(len, `${context} name bytes`);
    // Strict UTF-8 validation.
    try {
      const dec = new TextDecoder('utf-8', { fatal: true });
      return { name: dec.decode(bytes), bytes };
    } catch {
      fail(`Malformed UTF-8 in ${context} name`);
    }
  }

  readVec(readItem, context) {
    const count = this.readU32(`${context} count`);
    const items = [];
    for (let i = 0; i < count; i++) items.push(readItem(i));
    return items;
  }

  skipBytes(n, context) { this.readBytes(n, context); }
}

function readValType(r, context) {
  const b = r.readU8(context);
  const name = VALTYPE_NAMES.get(b);
  if (!name) fail(`Unsupported value type 0x${b.toString(16)} in ${context}`);
  return name;
}

function readFuncType(r, context) {
  const form = r.readU8(`${context} form`);
  if (form !== 0x60) fail(`Unsupported type form 0x${form.toString(16)} in ${context} (expected func 0x60)`);
  const params = r.readVec((i) => readValType(r, `${context} param[${i}]`), `${context} params`);
  const results = r.readVec((i) => readValType(r, `${context} result[${i}]`), `${context} results`);
  // WASM MVP allows at most 1 result; post-MVP multi-value exists. We accept length as encoded
  // (structural) but keep deterministic; do not guess semantics.
  return { params, results };
}

function readLimits(r, context) {
  const flags = r.readU32(`${context} limits flags`);
  if (flags !== 0 && flags !== 1) fail(`Invalid limits flags ${flags} in ${context}`);
  const min = r.readU32(`${context} limits min`);
  let max = null;
  if (flags === 1) max = r.readU32(`${context} limits max`);
  return { min, max };
}

function readTableType(r, context) {
  const refType = r.readU8(`${context} table reftype`);
  const refName = VALTYPE_NAMES.get(refType);
  if (refType !== 0x70 && refType !== 0x6f) {
    fail(`Unsupported table ref type 0x${refType.toString(16)} in ${context}`);
  }
  const limits = readLimits(r, context);
  return { refType: refName, limits };
}

function readMemoryType(r, context) {
  const limits = readLimits(r, context);
  return { limits };
}

function readGlobalType(r, context) {
  const valType = readValType(r, `${context} value type`);
  const mut = r.readU8(`${context} mutability`);
  if (mut !== 0 && mut !== 1) fail(`Invalid global mutability ${mut} in ${context}`);
  return { valType, mutable: mut === 1 };
}

function bytesEqual(a, b) {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return false;
  return true;
}

function hasI64InSignature(sig) {
  return sig.params.includes('i64') || sig.results.includes('i64');
}

function inspectWasmBinary(input) {
  const bytes = input instanceof Uint8Array ? input : (Buffer.isBuffer(input) ? new Uint8Array(input) : null);
  if (!bytes) fail('WASM input must be a Uint8Array or Buffer');

  // Full semantic validation prepass (no instantiation / no imports / no exports called).
  // Structural inspection below extracts ABI-relevant facts only after this passes.
  if (typeof WebAssembly !== 'object' || typeof WebAssembly.Module !== 'function') {
    fail('WebAssembly.Module validation is unavailable; refusing to return unvalidated inspection result');
  }
  try {
    new WebAssembly.Module(bytes);
  } catch (e) {
    fail(`WASM validation failed: ${e && e.message ? e.message : String(e)}`);
  }

  const r = new Reader(bytes);
  if (r.remaining() < 8) fail('WASM binary is too short (missing header)');
  const magic = r.readBytes(4, 'magic');
  for (let i = 0; i < 4; i++) {
    if (magic[i] !== WASM_MAGIC[i]) fail('Invalid WASM magic header');
  }
  // version: little-endian u32
  const v0 = r.readU8('version byte 0');
  const v1 = r.readU8('version byte 1');
  const v2 = r.readU8('version byte 2');
  const v3 = r.readU8('version byte 3');
  const version = (v0 | (v1 << 8) | (v2 << 16) | ((v3 << 24) >>> 0)) >>> 0;
  if (version !== WASM_VERSION_V1) fail(`Unsupported WASM version ${version} (expected 1)`);

  const customSections = [];
  let types = null;
  let imports = null;
  let funcTypeIndices = null;
  let globals = null;
  let exports = null;

  let lastNonCustomOrder = 0;
  const seenNonCustom = new Set();
  let codeBodies = null; // [{locals:[{count,type}]}]
  let dataCountValue = null;
  let dataSectionCount = null;
  let startFuncIndex = null;
  let parsedDefinedTableCount = 0;
  let parsedDefinedMemoryCount = 0;

  while (!r.eof()) {
    const sectionId = r.readU8('section id');
    const sectionSize = r.readU32('section size');
    if (r.remaining() < sectionSize) fail(`Section ${sectionId} size exceeds remaining binary`);
    const sectionStart = r.pos;
    const sectionEnd = sectionStart + sectionSize;

    if (sectionId !== SECTION.custom) {
      if (sectionId < 1 || sectionId > 12) fail(`Unknown non-custom section id ${sectionId}`);
      if (seenNonCustom.has(sectionId)) fail(`Duplicate non-custom section id ${sectionId}`);
      const order = SECTION_ORDER.get(sectionId);
      if (!order) fail(`Unknown non-custom section id ${sectionId}`);
      // Enforce canonical WASM section order (DataCount comes before Code).
      if (order < lastNonCustomOrder) fail(`Out-of-order non-custom section id ${sectionId}`);
      seenNonCustom.add(sectionId);
      lastNonCustomOrder = order;
    }

    const sr = new Reader(bytes.slice(sectionStart, sectionEnd));
    // sr is a view; but positions relative. Easier use same bytes with temp reader by adjusting.
    // We'll use a sub-reader.
    const payload = bytes.slice(sectionStart, sectionEnd);
    const pr = new Reader(payload);

    switch (sectionId) {
      case SECTION.custom: {
        const { name, bytes: nameBytes } = pr.readName('custom section');
        const payloadBytes = payload.slice(pr.pos); // exact remaining bytes
        pr.pos = payload.length; // consumed
        customSections.push({
          name,
          nameBytes: Array.from(nameBytes),
          payload: Array.from(payloadBytes),
          payloadBytes,
        });
        break;
      }
      case SECTION.type: {
        types = pr.readVec((i) => readFuncType(pr, `type[${i}]`), 'type section');
        break;
      }
      case SECTION.import: {
        imports = pr.readVec((i) => {
          const mod = pr.readName(`import[${i}] module`).name;
          const name = pr.readName(`import[${i}] name`).name;
          const kindCode = pr.readU8(`import[${i}] kind`);
          let kind;
          let typeIndex = null;
          let globalType = null;
          let tableType = null;
          let memoryType = null;
          if (kindCode === 0x00) {
            kind = 'func';
            typeIndex = pr.readU32(`import[${i}] func type index`);
          } else if (kindCode === 0x01) {
            kind = 'table';
            tableType = readTableType(pr, `import[${i}] table`);
          } else if (kindCode === 0x02) {
            kind = 'memory';
            memoryType = readMemoryType(pr, `import[${i}] memory`);
          } else if (kindCode === 0x03) {
            kind = 'global';
            globalType = readGlobalType(pr, `import[${i}] global`);
          } else {
            fail(`Unsupported import kind 0x${kindCode.toString(16)} in import[${i}]`);
          }
          return { module: mod, name, kind, typeIndex, globalType, tableType, memoryType };
        }, 'import section');
        break;
      }
      case SECTION.function: {
        funcTypeIndices = pr.readVec((i) => pr.readU32(`func[${i}] type index`), 'function section');
        break;
      }
      case SECTION.table: {
        // parse to validate boundaries/structure
        const tables = pr.readVec((i) => readTableType(pr, `table[${i}]`), 'table section');
        parsedDefinedTableCount = tables.length;
        break;
      }
      case SECTION.memory: {
        const mems = pr.readVec((i) => readMemoryType(pr, `memory[${i}]`), 'memory section');
        parsedDefinedMemoryCount = mems.length;
        break;
      }
      case SECTION.global: {
        globals = pr.readVec((i) => {
          const globalType = readGlobalType(pr, `global[${i}]`);
          // init expr: parse minimal constant instructions until end 0x0b
          const init = readInitExpr(pr, `global[${i}] init expr`);
          return { globalType, init };
        }, 'global section');
        break;
      }
      case SECTION.export: {
        exports = pr.readVec((i) => {
          const name = pr.readName(`export[${i}] name`).name;
          const kindCode = pr.readU8(`export[${i}] kind`);
          let kind;
          if (kindCode === 0x00) kind = 'func';
          else if (kindCode === 0x01) kind = 'table';
          else if (kindCode === 0x02) kind = 'memory';
          else if (kindCode === 0x03) kind = 'global';
          else fail(`Unsupported export kind 0x${kindCode.toString(16)} in export[${i}]`);
          const index = pr.readU32(`export[${i}] index`);
          return { name, kind, index };
        }, 'export section');
        break;
      }
      case SECTION.start: {
        startFuncIndex = pr.readU32('start function index');
        break;
      }
      case SECTION.code: {
        codeBodies = pr.readVec((i) => {
          const bodySize = pr.readU32(`code[${i}] body size`);
          if (pr.remaining() < bodySize) fail(`code[${i}] body size exceeds section`);
          const body = pr.readBytes(bodySize, `code[${i}] body`);
          const br = new Reader(body);
          const locals = br.readVec((j) => {
            const count = br.readU32(`code[${i}] locals[${j}] count`);
            const valType = readValType(br, `code[${i}] locals[${j}] type`);
            return { count, valType };
          }, `code[${i}] local decls`);
          // Do not decode instructions; local decls are enough for i64-local detection.
          return { locals };
        }, 'code section');
        break;
      }
      case SECTION.data: {
        dataSectionCount = pr.readU32('data section count');
        // Full validity checked by prepass; skip remaining bounded payload.
        pr.pos = payload.length;
        break;
      }
      case SECTION.dataCount: {
        dataCountValue = pr.readU32('data count');
        break;
      }
      case SECTION.element: {
        // not needed; bounded by section size (prepass validated)
        break;
      }
      default:
        fail(`Unknown section id ${sectionId}`);
    }

    if (pr.pos !== payload.length) {
      // For sections we don't fully parse (code/data/element/dataCount/start/table/memory parsed fully except bulk cases?),
      // require full consumption for sections we do parse.
      const fullyParsed = new Set([SECTION.custom, SECTION.type, SECTION.import, SECTION.function, SECTION.table, SECTION.memory, SECTION.global, SECTION.export, SECTION.start]);
      if (fullyParsed.has(sectionId)) {
        fail(`Trailing bytes in section ${sectionId}`);
      }
    }

    r.pos = sectionEnd;
  }

  // Defaults
  types = types || [];
  imports = imports || [];
  funcTypeIndices = funcTypeIndices || [];
  globals = globals || [];
  exports = exports || [];

  // Validate type indices and build resolved function/global spaces.
  const importedFuncs = [];
  const importedGlobals = [];
  const importedTables = [];
  const importedMemories = [];
  for (const imp of imports) {
    if (imp.kind === 'func') {
      if (imp.typeIndex >= types.length) fail(`Invalid imported func type index ${imp.typeIndex}`);
      const sig = types[imp.typeIndex];
      importedFuncs.push({ module: imp.module, name: imp.name, typeIndex: imp.typeIndex, signature: sig });
    } else if (imp.kind === 'global') {
      importedGlobals.push({ module: imp.module, name: imp.name, globalType: imp.globalType });
    } else if (imp.kind === 'table') {
      importedTables.push(imp);
    } else if (imp.kind === 'memory') {
      importedMemories.push(imp);
    }
  }

  const definedFuncs = funcTypeIndices.map((typeIndex, i) => {
    if (typeIndex >= types.length) fail(`Invalid defined func type index ${typeIndex} at function[${i}]`);
    return { definedIndex: i, functionIndex: importedFuncs.length + i, typeIndex, signature: types[typeIndex] };
  });
  const definedGlobals = globals.map((g, i) => {
    // global.get init may reference only imported globals (and must be in range).
    if (g.init && g.init.globalGetIndex !== null) {
      const idx = g.init.globalGetIndex;
      if (idx >= importedGlobals.length) {
        fail(`Invalid global.get index ${idx} in global[${i}] init (must reference imported global)`);
      }
    }
    return { definedIndex: i, globalIndex: importedGlobals.length + i, globalType: g.globalType };
  });

  const allFuncs = [
    ...importedFuncs.map((f, i) => ({ ...f, functionIndex: i, isImport: true })),
    ...definedFuncs.map((f) => ({ module: null, name: null, ...f, isImport: false })),
  ];
  // Attach functionIndex to importedFuncs entries for convenience.
  for (let i = 0; i < importedFuncs.length; i++) importedFuncs[i].functionIndex = i;

  // Structural consistency checks (full validation prepass also catches these).
  if (codeBodies !== null) {
    if (codeBodies.length !== definedFuncs.length) {
      fail(`Function/code section count mismatch: func=${definedFuncs.length} code=${codeBodies.length}`);
    }
  } else if (definedFuncs.length > 0) {
    fail(`Function/code section count mismatch: func=${definedFuncs.length} code=0`);
  }
  if (dataCountValue !== null) {
    const actualData = dataSectionCount === null ? 0 : dataSectionCount;
    // If data section exists, counts must match. If data section absent, prepass catches; keep defensive.
    if (dataSectionCount !== null && dataCountValue !== dataSectionCount) {
      fail(`DataCount/data section count mismatch: datacount=${dataCountValue} data=${dataSectionCount}`);
    }
    if (dataSectionCount === null && dataCountValue !== 0) {
      fail(`DataCount/data section count mismatch: datacount=${dataCountValue} data=0`);
    }
  }
  if (startFuncIndex !== null && startFuncIndex >= allFuncs.length) {
    fail(`Invalid start function index ${startFuncIndex}`);
  }
  const allGlobals = [
    ...importedGlobals.map((g, i) => ({ ...g, globalIndex: i, isImport: true })),
    ...definedGlobals.map((g) => ({ module: null, name: null, ...g, isImport: false })),
  ];

  const definedTableCount = 0; // table section parsing currently not stored beyond validation; prepass ensures validity
  const definedMemoryCount = 0;
  // We need table/memory counts for export index checks. Count by rescanning imports/types already known.
  const importedTableCount = importedTables.length;
  const importedMemoryCount = importedMemories.length;
  // Tables/memories were validated structurally but not stored; recompute from sections by minimal scan? not stored.
  // Instead, infer from export validation by relying on prepass for count semantics? No: need deterministic fail-closed.
  // So store counts during parsing.
  const totalTableCount = importedTableCount + parsedDefinedTableCount;
  const totalMemoryCount = importedMemoryCount + parsedDefinedMemoryCount;

  const resolvedExports = exports.map((ex) => {
    if (ex.kind === 'func') {
      if (ex.index >= allFuncs.length) fail(`Invalid export function index ${ex.index} for ${ex.name}`);
      const fn = allFuncs[ex.index];
      return { name: ex.name, kind: 'func', index: ex.index, signature: fn.signature, isImport: fn.isImport };
    }
    if (ex.kind === 'global') {
      if (ex.index >= allGlobals.length) fail(`Invalid export global index ${ex.index} for ${ex.name}`);
      const g = allGlobals[ex.index];
      return { name: ex.name, kind: 'global', index: ex.index, globalType: g.globalType, isImport: g.isImport };
    }
    if (ex.kind === 'table') {
      if (ex.index >= totalTableCount) fail(`Invalid export table index ${ex.index} for ${ex.name}`);
      return { name: ex.name, kind: 'table', index: ex.index };
    }
    if (ex.kind === 'memory') {
      if (ex.index >= totalMemoryCount) fail(`Invalid export memory index ${ex.index} for ${ex.name}`);
      return { name: ex.name, kind: 'memory', index: ex.index };
    }
    return { name: ex.name, kind: ex.kind, index: ex.index };
  });

  const externalI64Carriers = [];
  for (const f of importedFuncs) {
    f.signature.params.forEach((t, i) => { if (t === 'i64') externalI64Carriers.push({ location: 'import_func_param', module: f.module, name: f.name, index: i, valueType: 'i64' }); });
    f.signature.results.forEach((t, i) => { if (t === 'i64') externalI64Carriers.push({ location: 'import_func_result', module: f.module, name: f.name, index: i, valueType: 'i64' }); });
  }
  for (const ex of resolvedExports) {
    if (ex.kind === 'func') {
      ex.signature.params.forEach((t, i) => { if (t === 'i64') externalI64Carriers.push({ location: 'export_func_param', name: ex.name, index: i, valueType: 'i64' }); });
      ex.signature.results.forEach((t, i) => { if (t === 'i64') externalI64Carriers.push({ location: 'export_func_result', name: ex.name, index: i, valueType: 'i64' }); });
    } else if (ex.kind === 'global') {
      if (ex.globalType.valType === 'i64') externalI64Carriers.push({ location: 'export_global', name: ex.name, valueType: 'i64', mutable: ex.globalType.mutable });
    }
  }
  for (const g of importedGlobals) {
    if (g.globalType.valType === 'i64') externalI64Carriers.push({ location: 'import_global', module: g.module, name: g.name, valueType: 'i64', mutable: g.globalType.mutable });
  }

  // Internal-only i64 type observations (separate from external carriers).
  const exportedFuncIndices = new Set(resolvedExports.filter((e) => e.kind === 'func').map((e) => e.index));
  const exportedGlobalIndices = new Set(resolvedExports.filter((e) => e.kind === 'global').map((e) => e.index));
  const internalI64Observations = [];

  // Non-exported defined function signatures containing i64.
  for (const f of definedFuncs) {
    if (hasI64InSignature(f.signature) && !exportedFuncIndices.has(f.functionIndex)) {
      internalI64Observations.push({
        location: 'defined_func_signature',
        functionIndex: f.functionIndex,
        typeIndex: f.typeIndex,
        signature: f.signature,
      });
    }
  }

  // Internal defined globals with i64 type (not exported).
  for (const g of definedGlobals) {
    if (g.globalType.valType === 'i64' && !exportedGlobalIndices.has(g.globalIndex)) {
      internalI64Observations.push({
        location: 'defined_global',
        globalIndex: g.globalIndex,
        globalType: g.globalType,
      });
    }
  }

  // i64 local declarations in function bodies (only local decls scanned; no instruction decode).
  if (codeBodies) {
    for (let i = 0; i < codeBodies.length; i++) {
      const body = codeBodies[i];
      const fn = definedFuncs[i];
      for (let j = 0; j < body.locals.length; j++) {
        const local = body.locals[j];
        if (local.valType === 'i64') {
          internalI64Observations.push({
            location: 'code_local_decl',
            functionIndex: fn ? fn.functionIndex : importedFuncs.length + i,
            localDeclIndex: j,
            count: local.count,
            valType: 'i64',
          });
        }
      }
    }
  }

  // i64 function types present in type section (including unused types).
  // Mark external use when type is referenced by imported/exported function signatures.
  const externalFuncTypeIndices = new Set();
  for (const f of importedFuncs) externalFuncTypeIndices.add(f.typeIndex);
  for (const ex of resolvedExports) if (ex.kind === 'func') {
    const fn = allFuncs[ex.index];
    if (fn) externalFuncTypeIndices.add(fn.typeIndex);
  }
  for (let ti = 0; ti < types.length; ti++) {
    const t = types[ti];
    if (hasI64InSignature(t) && !externalFuncTypeIndices.has(ti)) {
      internalI64Observations.push({
        location: 'type_section_func_type',
        typeIndex: ti,
        signature: t,
      });
    }
  }

  return {
    wasmVersion: version,
    customSections: customSections.map((s) => ({ name: s.name, payload: s.payloadBytes, payloadBytes: Array.from(s.payloadBytes) })),
    types,
    imports: imports.map((imp) => ({
      module: imp.module,
      name: imp.name,
      kind: imp.kind,
      ...(imp.kind === 'func' ? { typeIndex: imp.typeIndex, signature: types[imp.typeIndex] } : {}),
      ...(imp.kind === 'global' ? { globalType: imp.globalType } : {}),
      ...(imp.kind === 'table' ? { tableType: imp.tableType } : {}),
      ...(imp.kind === 'memory' ? { memoryType: imp.memoryType } : {}),
    })),
    exports: resolvedExports,
    definedFunctionTypeIndices: [...funcTypeIndices],
    importedFunctions: importedFuncs,
    definedFunctions: definedFuncs,
    importedGlobals,
    definedGlobals,
    externalI64Carriers,
    // Backward-compatible name: contains internal-only function signatures with i64.
    internalI64Signatures: internalI64Observations.filter((o) => o.location === 'defined_func_signature'),
    internalI64Observations,
    hasExternalI64Carrier: externalI64Carriers.length > 0,
    hasInternalI64Signature: internalI64Observations.some((o) => o.location === 'defined_func_signature'),
    hasInternalI64Type: internalI64Observations.length > 0,
  };
}

// Minimal init expression reader for globals (constants + end). Fail closed on unknown opcodes.
function readInitExpr(r, context) {
  // Minimal constant expression support: i32.const, i64.const, f32.const, f64.const,
  // global.get, ref.null, ref.func, then end(0x0b).
  let globalGetIndex = null;
  for (let limit = 0; limit < 32; limit++) {
    if (r.eof()) fail(`Unexpected end of ${context}`);
    const op = r.readU8(`${context} opcode`);
    if (op === 0x0b) return { globalGetIndex };
    switch (op) {
      case 0x41: // i32.const
        readSignedLeb(r, 32, `${context} i32.const`);
        break;
      case 0x42: // i64.const
        readSignedLeb(r, 64, `${context} i64.const`);
        break;
      case 0x43: // f32.const
        r.readBytes(4, `${context} f32.const`);
        break;
      case 0x44: // f64.const
        r.readBytes(8, `${context} f64.const`);
        break;
      case 0x23: // global.get
        globalGetIndex = r.readU32(`${context} global.get index`);
        break;
      case 0xd0: // ref.null
        r.readU8(`${context} ref.null heaptype`);
        break;
      case 0xd2: // ref.func
        r.readU32(`${context} ref.func index`);
        break;
      default:
        fail(`Unsupported init expression opcode 0x${op.toString(16)} in ${context}`);
    }
  }
  fail(`Init expression too long or missing end in ${context}`);
}

function readSignedLeb(r, bits, context) {
  let result = 0n;
  let shift = 0n;
  const maxBytes = Math.ceil((bits + 7) / 7); // i32:5, i64:10
  for (let i = 0; i < maxBytes; i++) {
    if (r.pos >= r.len) fail(`Unexpected end of WASM while reading ${context}`);
    const byte = BigInt(r.bytes[r.pos++]);
    const payload = byte & 0x7fn;
    const isLast = (byte & 0x80n) === 0n;

    if (i === maxBytes - 1) {
      const usedInFinal = BigInt(bits) - 7n * BigInt(i);
      if (usedInFinal <= 0n || usedInFinal > 7n) fail(`Invalid signed LEB128 encoding in ${context}`);
      const mask = (1n << usedInFinal) - 1n;
      const valueBits = payload & mask;
      result |= valueBits << shift;
      shift += usedInFinal;
      const signBit = ((payload >> (usedInFinal - 1n)) & 1n) === 1n;
      const extra = payload & (~mask & 0x7fn);
      const expectedExtra = signBit ? ((~mask) & 0x7fn) : 0n;
      if (extra !== expectedExtra) fail(`Invalid signed LEB128 encoding in ${context}`);
      if (!isLast) fail(`Invalid/overlong signed LEB128 encoding in ${context}`);
      if (signBit) result |= (-1n) << shift;
      const min = -(1n << BigInt(bits - 1));
      const max = (1n << BigInt(bits - 1)) - 1n;
      if (result < min || result > max) fail(`Signed LEB128 out of range in ${context}`);
      if (i > 0) {
        let needed = 1;
        let v = result;
        while (true) {
          const b = Number(v & 0x7fn);
          v >>= 7n;
          const signBitSet = (b & 0x40) !== 0;
          if ((v === 0n && !signBitSet) || (v === -1n && signBitSet)) break;
          needed++;
          if (needed > maxBytes) break;
        }
        if (i + 1 > needed) fail(`Overlong signed LEB128 encoding in ${context}`);
      }
      return result;
    }

    result |= payload << shift;
    shift += 7n;
    if (isLast) {
      if ((payload & 0x40n) !== 0n) result |= (-1n) << shift;
      const min = -(1n << BigInt(bits - 1));
      const max = (1n << BigInt(bits - 1)) - 1n;
      if (result < min || result > max) fail(`Signed LEB128 out of range in ${context}`);
      if (i > 0) {
        let needed = 1;
        let v = result;
        while (true) {
          const b = Number(v & 0x7fn);
          v >>= 7n;
          const signBitSet = (b & 0x40) !== 0;
          if ((v === 0n && !signBitSet) || (v === -1n && signBitSet)) break;
          needed++;
          if (needed > maxBytes) break;
        }
        if (i + 1 > needed) fail(`Overlong signed LEB128 encoding in ${context}`);
      }
      return result;
    }
  }
  fail(`Invalid/overlong signed LEB128 encoding in ${context}`);
}

module.exports = {
  inspectWasmBinary,
  WasmInspectError,
};
