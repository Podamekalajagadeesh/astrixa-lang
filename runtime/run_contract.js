#!/usr/bin/env node
/**
 * MVP Astrixcoin contract runner (NOT a chain/node).
 * Runs contract methods with JSON context/state persistence.
 *
 * Usage:
 *   node runtime/run_contract.js <contract.wat|wasm|ax> <Contract.method|method|selector|signature> [args_json] [--state state.json] [--abi contract.abi.json] [--context ctx.json] [--out receipt.json] [--quiet true]
 *   node runtime/run_contract.js exec <contract.wat|wasm|ax> --txs txs.json [--state state.json] [--abi contract.abi.json] [--out receipts.json] [--quiet true]
 *
 * txs.json: [{ "method": "mint", "args": [..], "context": {...} }, ...]
 * args: JSON array. Numbers/hex strings accepted for int-like ABI types; strings/0x-bytes for bytes.
 */
const fs = require("fs");
const path = require("path");
const crypto = require("crypto");

const { validateWasmBytes, AbiValidationError } = require("./abi_validation");

let memoryInstance = null;
let moduleAlloc = null;

function normalizeCStringPtr(ptr, name = "string pointer") {
  // WASM i32 values arrive as signed JS numbers; negative/non-integer values are invalid.
  if (!Number.isInteger(ptr) || ptr < 0) {
    throw new Error(`Invalid ${name}: ${ptr} (expected non-negative i32 offset)`);
  }
  return ptr >>> 0;
}

function readCStringBounds(ptr, name = "string pointer") {
  if (!memoryInstance) {
    throw new Error("Memory not initialized");
  }
  const memObj = memoryInstance.exports?.memory || memoryInstance.memory;
  // Fresh view each read (memory can grow).
  const bytes = new Uint8Array(memObj.buffer);
  const offset = normalizeCStringPtr(ptr, name);
  if (offset >= bytes.length) {
    throw new Error(`Invalid ${name}: ${ptr} is out of linear memory bounds (${bytes.length} bytes)`);
  }
  let end = offset;
  while (end < bytes.length && bytes[end] !== 0) {
    end++;
  }
  if (end >= bytes.length) {
    throw new Error(`Invalid ${name}: missing NUL terminator before end of linear memory`);
  }
  return { bytes, offset, end };
}

function cStringBytes(ptr) {
  const { bytes, offset, end } = readCStringBounds(ptr);
  return bytes.subarray(offset, end);
}
function cString(ptr) { return new TextDecoder("utf-8").decode(cStringBytes(ptr)); }
function axStorageKey(key, memoryInstance) {
  // MVP: Astrixcoin contract values/keys are i32 handles. Use numeric identity.
  // (Pointer-string hashing caused collisions with small numeric keys like addresses.)
  return `i:${key | 0}`;
}
function allocHostString(text) {
  const bytes = Buffer.from(String(text), "utf8");
  if (!memoryInstance || !moduleAlloc) throw new Error("WASM memory/allocator not ready");
  const ptr = moduleAlloc(bytes.length + 1);
  const mem = new Uint8Array(memoryInstance.exports.memory.buffer);
  mem.set(bytes, ptr);
  mem[ptr + bytes.length] = 0;
  return ptr;
}

function allocBytesFromHex(hex) {
  const h = hex.startsWith("0x") ? hex.slice(2) : hex;
  const clean = h.length % 2 === 0 ? h : "0" + h;
  const bytes = Buffer.from(clean, "hex");
  if (!memoryInstance || !moduleAlloc) throw new Error("WASM memory/allocator not ready");
  const ptr = moduleAlloc(bytes.length + 1);
  const mem = new Uint8Array(memoryInstance.exports.memory.buffer);
  mem.set(bytes, ptr);
  mem[ptr + bytes.length] = 0; // MVP sentinel
  return ptr;
}

function loadAbi(abiPath) {
  if (!abiPath || !fs.existsSync(abiPath)) return null;
  return JSON.parse(fs.readFileSync(abiPath, "utf8"));
}
function findMethod(abi, contractName, methodName) {
  if (!abi) return null;
  const c = abi.find(x => x.name === contractName) || abi[0];
  if (!c) return null;
  const m = (c.methods || []).find(x =>
    x.name === methodName ||
    x.wasm === methodName ||
    x.wasm_name === methodName ||
    x.wasm === `${c.name}__${methodName}` ||
    x.wasm_name === `${c.name}__${methodName}` ||
    x.selector === methodName ||
    x.signature === methodName
  );
  return { contract: c, method: m || null };
}
function parseArgs(argv) {
  const out = { positional: [], flags: {} };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a.startsWith("--")) {
      const raw = a.slice(2);
      const k = raw.replace(/-/g, "_");
      const next = argv[i+1];
      const val = (next === undefined || String(next).startsWith("--")) ? "true" : (i++, next);
      out.flags[k] = val;
      out.flags[raw] = val;
    } else out.positional.push(a);
  }
  return out;
}

function ctxFromFlags(flags) {
  const ctx = {};
  for (const k of ["sender","value","origin","gas_price","block_number","block_timestamp","block_coinbase","gas_left","gas"]) {
    if (flags[k] !== undefined) ctx[k] = flags[k];
  }
  if (ctx.gas_left === undefined && ctx.gas !== undefined) ctx.gas_left = ctx.gas;
  return ctx;
}

function parseIntish(v) {
  if (typeof v === "number") return v|0;
  if (typeof v === "bigint") return Number(v)|0;
  if (typeof v === "string") {
    const s = v.trim();
    if (/^-?0x[0-9a-fA-F]+$/.test(s) || /^0x[0-9a-fA-F]+$/.test(s)) return Number.parseInt(s, 16) | 0;
    if (/^-?[0-9]+$/.test(s)) return Number.parseInt(s, 10) | 0;
  }
  return Number(v)|0;
}

function formatValueByType(value, ty) {
  const t = String(ty || "").toLowerCase();
  if (t === "bool") return (value|0) !== 0;
  if (t === "address") return "0x" + ((value>>>0).toString(16).padStart(8, "0"));
  if (t === "bytes32") return "0x" + ((value>>>0).toString(16).padStart(8, "0")); // MVP i32-backed
  if (t === "u256" || t === "u64" || t === "int" || t === "map") return value|0;
  if (t === "string" || t === "bytes") {
    try { return cString(value|0); } catch { return value|0; }
  }
  return value|0;
}

function formatStateForAbi(state, abiContract) {
  if (!abiContract || !state || !state.fields) return state;
  const out = { ...state, fields_typed: {}, fields_raw: state.fields };
  for (const f of (abiContract.state || [])) {
    if (Object.prototype.hasOwnProperty.call(state.fields, f.name)) {
      out.fields_typed[f.name] = { type: f.type, value: formatValueByType(state.fields[f.name], f.type), raw: state.fields[f.name] };
    }
  }
  return out;
}

function formatReturn(value, ty) {
  return formatValueByType(value, ty);
}

function ensureCompiled(input) {
  if (!input.endsWith(".ax")) return input;
  const { spawnSync } = require("child_process");
  const candidates = [
    path.join(process.cwd(), "compiler", "target", "debug", "astrixa"),
    path.join(process.cwd(), "compiler", "target", "release", "astrixa"),
  ].filter(p => fs.existsSync(p));
  candidates.sort((a,b)=>fs.statSync(b).mtimeMs - fs.statSync(a).mtimeMs);
  const bin = candidates[0] || null;
  if (!bin) throw new Error("Cannot run .ax directly: build compiler first (`cargo build --manifest-path compiler/Cargo.toml --release`)");
  const r = spawnSync(bin, [input], { encoding: "utf8" });
  if (r.status !== 0) throw new Error(`compile failed:\n${r.stdout}\n${r.stderr}`);
  return input.replace(/\.ax$/, ".wat");
}

function buildImportObject(ctx = {}) {
  const {
    charge = (n) => {
      const next = ((global.__ax_gas_left | 0) - (n | 0)) | 0;
      global.__ax_gas_left = next;
      if (next < 0) throw new Error("out of gas");
    },
    events = [],
    contract = null,
    quiet = true,
  } = ctx;

  return {
    env: {
      print_int(n){ console.log(n); }, println_int(n){ console.log(n); },
      print_text(ptr){ console.log(cString(ptr)); }, println_text(ptr){ console.log(cString(ptr)); },
      len(ptr){ return cString(ptr).length; }, string_eq(a,b){ return cString(a)===cString(b)?1:0; },
      abs(n){return Math.abs(n)|0;}, pow(b,e){return Math.pow(b,e)|0;}, sqrt(n){return Math.floor(Math.sqrt(n))|0;},
      min(a,b){return Math.min(a,b)|0;}, max(a,b){return Math.max(a,b)|0;},
      rand(max){ max=max|0; return max<=0?0:Math.floor(Math.random()*max); },
      time(){ return Date.now()|0; }, sleep(){}, input(){ return 0; }, exit(c){ process.exit(c|0); },
      panic(ptr){ throw new Error("panic: "+cString(ptr)); },
      gas_left(){ return (global.__ax_gas_left|0); },
      gas_charge(amount){ charge(amount|0); },
      emit(ptr){ 
        charge(100); 
        let msg = ""; try { msg = cString(ptr); } catch {} 
        const ev = { ptr: ptr|0, msg };
        try {
          const dv = new DataView(memoryInstance.exports.memory.buffer);
          const candidates = (contract?.events || []).map(e => {
            const vals = (e.fields||[]).map((f,i)=>{
              const raw = dv.getInt32((ptr|0) + i*4, true);
              return { name:f.name, type:f.type, value: raw, formatted: formatValueByType(raw, f.type) };
            });
            return { name: e.name, signature: e.signature, selector: e.selector, fields: vals };
          });
          if (candidates.length === 1) Object.assign(ev, { decoded: candidates[0] });
          else if (candidates.length > 1) ev.decoded_candidates = candidates;
        } catch {}
        events.push(ev); 
        if (!quiet) console.log(`🧾 EVENT ${ev.decoded ? ev.decoded.name : (msg || ("ptr="+(ptr|0)))}` + (ev.decoded ? ` ${JSON.stringify(ev.decoded.fields)}` : "")); 
      },
      storage_get(key){ charge(20); return (global.__ax_storage.get(axStorageKey(key,memoryInstance))|0); },
      storage_set(key,val){ charge(100); global.__ax_storage.set(axStorageKey(key,memoryInstance), val|0); },
      storage_map_get(mapId,key){ charge(20); const m=global.__ax_storage_maps.get(mapId|0)||new Map(); return (m.get(axStorageKey(key,memoryInstance))|0); },
      storage_map_set(mapId,key,val){ charge(100); const id=mapId|0; let m=global.__ax_storage_maps.get(id); if(!m){m=new Map(); global.__ax_storage_maps.set(id,m);} m.set(axStorageKey(key,memoryInstance), val|0); },
      hash(ptr){ charge(20); return allocHostString(crypto.createHash("sha256").update(Buffer.from(cStringBytes(ptr))).digest("hex")); },
      sha256(ptr){ charge(20); return allocHostString(crypto.createHash("sha256").update(Buffer.from(cStringBytes(ptr))).digest("hex")); },
      keccak(ptr){ charge(20); return allocHostString("0x" + crypto.createHash("sha256").update(Buffer.from(cStringBytes(ptr))).digest("hex")); },
      web3_get_balance(){ return allocHostString("0"); }, web3_transfer(){ return allocHostString("0x0"); }, web3_call(){ return allocHostString("0x"); }, web3_gas_price(){ return allocHostString("0"); },
      ai_ask(){ return allocHostString("{}"); }, ai_generate(){ return allocHostString(""); }, ai_classify(){ return allocHostString("unknown"); }, ai_embed(){ return allocHostString("[]"); },
    }
  };
}

async function runOne(input, methodSpec, args, statePath, abiPath, ctx, flags, quietOverride) {
  const quiet = quietOverride ?? (flags.quiet === "true");
  let bytes;
  const inputPath = ensureCompiled(input);
  const abi = loadAbi(abiPath);
  const [contractNameMaybe, methodNameMaybe] = methodSpec.includes(".") ? methodSpec.split(".", 2) : [abi?.[0]?.name, methodSpec];
  const found = findMethod(abi, contractNameMaybe, methodNameMaybe) || { contract: abi?.[0], method: null };
  const contract = found.contract;
  const method = found.method;
  if (!method && abi) {
    const names = (contract?.methods || []).map(m => m.name || m.wasm_name || m.wasm);
    throw new Error(`Method not found: ${methodSpec}` + (names.length ? ` (available: ${names.join(", ")})` : ""));
  }
  if (method && Array.isArray(method.params) && args.length !== method.params.length) {
    throw new Error(`Argument count mismatch for ${method.name}: expected ${method.params.length}, got ${args.length}`);
  }
  const wasmName = method?.wasm || method?.wasm_name || ((contract && methodNameMaybe && !methodNameMaybe.startsWith("0x") && !methodNameMaybe.includes("(") && !methodNameMaybe.includes("__")) ? `${contract.name}__${methodNameMaybe}` : methodSpec);

  const persisted = flags.__stateObj ?? (statePath && fs.existsSync(statePath) ? JSON.parse(fs.readFileSync(statePath, "utf8")) : {});
  global.__ax_storage = new Map(Object.entries(persisted.storage || {}));
  global.__ax_storage_maps = new Map();
  global.__ax_gas_left = (ctx.gas_left ?? 1000000) | 0;
  const gasStart = global.__ax_gas_left | 0;
  const events = [];
  const charge = (n) => {
    const next = ((global.__ax_gas_left | 0) - (n | 0)) | 0;
    global.__ax_gas_left = next;
    if (next < 0) throw new Error("out of gas");
  };

  if (inputPath.endsWith(".wat")) {
    let wabt; try { wabt = require("wabt"); } catch { throw new Error("Install wabt to run .wat (npm i wabt) or compile to .wasm"); }
    const wabtMod = await wabt();
    const parsed = wabtMod.parseWat(inputPath, fs.readFileSync(inputPath, "utf8"));
    const binary = parsed.toBinary({ write_debug_names: false, log: false });
    bytes = Buffer.from(binary.buffer);
  } else {
    bytes = fs.readFileSync(inputPath);
  }

  // ABI/structural validation before instantiation (contract runner is ABI v0-only).
  validateWasmBytes(new Uint8Array(bytes), { runtimeKind: 'contract' });

  const importObject = buildImportObject({ charge, events, contract, quiet });
  const { instance } = await WebAssembly.instantiate(bytes, importObject);
  memoryInstance = instance;
  moduleAlloc = instance.exports.__alloc;

  const state = flags.__stateObj ?? (statePath && fs.existsSync(statePath) ? JSON.parse(fs.readFileSync(statePath, "utf8")) : { fields: {}, maps: {} });
  const fields = contract?.state || [];
  const statePtr = moduleAlloc ? moduleAlloc(Math.max(4, fields.length * 4)) : 0;
  let mem = new DataView(instance.exports.memory.buffer);
  fields.forEach((f, i) => {
    let v = (state.fields && (f.name in state.fields)) ? state.fields[f.name] : 0;
    if (String(f.type).toLowerCase() === "map" && (parseIntish(v)|0) === 0) v = (i + 1) | 0;
    mem.setInt32(statePtr + i*4, parseIntish(v), true);
  });
  if (state.maps && contract) {
    for (const [fname, entries] of Object.entries(state.maps)) {
      const field = fields.find(f=>f.name===fname);
      if (!field || field.slot == null) continue;
      const mapId = mem.getInt32(statePtr + (field.slot*4), true) | 0;
      let m = global.__ax_storage_maps.get(mapId|0); if(!m){m=new Map(); global.__ax_storage_maps.set(mapId|0,m);}
      for (const [k,v] of Object.entries(entries)) m.set(k, Number(v)|0);
    }
  }

  const fn = instance.exports[wasmName];
  if (typeof fn !== "function") throw new Error(`Export not found: ${wasmName}`);
  const sender = parseIntish(ctx.sender ?? 0);
  const value = parseIntish(ctx.value ?? 0);
  const origin = parseIntish(ctx.origin ?? sender);
  const gasPrice = parseIntish(ctx.gas_price ?? 0);
  const blockNumber = parseIntish(ctx.block_number ?? 0);
  const blockTimestamp = parseIntish(ctx.block_timestamp ?? 0);
  const blockCoinbase = parseIntish(ctx.block_coinbase ?? 0);

  const callArgs = [statePtr, sender, value, origin, gasPrice, blockNumber, blockTimestamp, blockCoinbase];
  const params = method?.params || [];
  for (let i=0;i<args.length;i++) {
    const a = args[i];
    const p = params[i];
    const ty = (p?.type || "").toLowerCase();
    if (typeof a === "string") {
      if (["int","u256","u64","address","bytes32","bool","map"].includes(ty)) callArgs.push(parseIntish(a));
      else if (ty === "bytes" && /^0x[0-9a-fA-F]*$/.test(a)) callArgs.push(allocBytesFromHex(a));
      else callArgs.push(allocHostString(a));
    } else if (typeof a === "number") callArgs.push(a|0);
    else if (typeof a === "boolean") callArgs.push(a?1:0);
    else callArgs.push(Number(a)|0);
  }
  let result;
  let error = null;
  try {
    result = fn(...callArgs);
  } catch (e) {
    error = String(e && e.message ? e.message : e);
  }

  mem = new DataView(instance.exports.memory.buffer);
  const outState = { fields: {}, maps: {}, storage: Object.fromEntries([...global.__ax_storage.entries()]) };
  fields.forEach((f, i) => { outState.fields[f.name] = mem.getInt32(statePtr + i*4, true); });
  fields.filter(f => String(f.type).toLowerCase() === "map" && f.slot != null).forEach(f => {
    const mapId = mem.getInt32(statePtr + (f.slot*4), true) | 0;
    const m = global.__ax_storage_maps.get(mapId|0) || new Map();
    const obj = {}; for (const [k,v] of m.entries()) obj[k]=v; outState.maps[f.name]=obj;
  });
  const ok = !error;
  const dryRun = flags["dry-run"] === "true";
  flags.__stateObj = outState;
  if (statePath && !dryRun && (ok || flags["keep-state-on-error"] === "true")) fs.writeFileSync(statePath, JSON.stringify(outState, null, 2));
  if (ok) charge(1);
  const gasLeft = (global.__ax_gas_left|0);
  const gasUsed = (gasStart - gasLeft) | 0;
  const formattedResult = ok ? formatReturn(result, method?.returns) : null;
  const stateOut = formatStateForAbi(outState, contract);
  const txHash = crypto.createHash("sha256").update(JSON.stringify({
    contract: contract?.name || null,
    method: method?.name || methodNameMaybe,
    selector: method?.selector || null,
    args,
    context: ctx,
  })).digest("hex");
  return { ok, tx_hash: "0x" + txHash, dry_run: dryRun, contract: contract?.name || null, wasm: wasmName, method: method?.name || methodNameMaybe, signature: method?.signature || null, selector: method?.selector || null, result: ok ? result : null, result_formatted: formattedResult, return_type: method?.returns || null, error, gas_used: gasUsed, gas_left: gasLeft < 0 ? 0 : gasLeft, events, state: stateOut };
}

const USAGE = `Usage:
  node runtime/run_contract.js <contract.wat|wasm|ax> <method|selector|signature> [args_json] [--state state.json] [--abi contract.abi.json] [--context ctx.json] [--out receipt.json] [--quiet true] [--dry-run true]
  node runtime/run_contract.js exec <contract.wat|wasm|ax> --txs txs.json [--state state.json] [--abi contract.abi.json] [--out receipts.json] [--quiet true] [--dry-run true]
  node runtime/run_contract.js inspect <contract.wat|wasm|ax> [--abi contract.abi.json] [--out abi.json]

Notes:
  - Local MVP runner only (no chain/node/signatures/mempool).
  - args/context accept JSON inline or file path.
  - txs.json: [{"method":"mint","args":[1,2],"context":{"sender":1}}]`;

async function main() {
  const { positional, flags } = parseArgs(process.argv.slice(2));
  if (flags.help === "true" || positional[0] === "--help" || positional[0] === "help") {
    console.log(USAGE);
    return;
  }
  if (positional.length < 1) {
    console.error(USAGE);
    process.exit(1);
  }

  if (positional[0] === "inspect") {
    const input = positional[1];
    if (!input) throw new Error("inspect requires <contract.ax|wat|wasm>");
    const inputPath = ensureCompiled(input);
    const abiPath = flags.abi || inputPath.replace(/\.wat$/, ".abi.json").replace(/\.wasm$/, ".abi.json");
    const abi = loadAbi(abiPath);
    if (!abi) throw new Error(`ABI not found: ${abiPath}`);
    const out = { ok: true, abiPath, contracts: abi };
    if (flags.out) fs.writeFileSync(flags.out, JSON.stringify(out, null, 2));
    console.log(JSON.stringify(out, null, 2));
    return;
  }

  if (positional[0] === "exec") {
    const input = positional[1];
    if (!input || !flags.txs) throw new Error("exec requires <input> and --txs txs.json");
    const inputPath = ensureCompiled(input);
    const abiPath = flags.abi || inputPath.replace(/\.wat$/, ".abi.json").replace(/\.wasm$/, ".abi.json");
    const txs = JSON.parse(fs.readFileSync(flags.txs, "utf8"));
    const receipts = [];
    const batchFlags = { ...flags };
    for (const tx of txs) {
      const methodSpec = tx.method || tx.selector || tx.signature;
      if (!methodSpec) throw new Error("tx missing method/selector/signature");
      const ctx = { ...ctxFromFlags(flags), ...(tx.context || {}) };
      const args = tx.args || [];
      const txFlags = { ...batchFlags };
      if (tx.dry_run === true || tx.dryRun === true) txFlags["dry-run"] = "true";
      if (tx.quiet === true) txFlags.quiet = "true";
      const receipt = await runOne(inputPath, methodSpec, args, txFlags.state || flags.state, txFlags.abi || abiPath, ctx, txFlags, true);
      batchFlags.__stateObj = txFlags.__stateObj; // carry in-memory state across batch
      receipts.push({ ...receipt, tx: { method: methodSpec, args, context: ctx } });
      if (!receipt.ok && (txFlags["stop-on-error"] ?? flags["stop-on-error"]) !== "false") break;
    }
    const out = { ok: receipts.every(r => r.ok), receipts, statePath: flags.state || null };
    if (flags.out) fs.writeFileSync(flags.out, JSON.stringify(out, null, 2));
    console.log(JSON.stringify(out, null, 2));
    if (!out.ok) process.exit(1);
    return;
  }

  if (positional.length < 2) {
    console.error(USAGE);
    process.exit(1);
  }
  const input = positional[0];
  const methodSpec = positional[1];
  const argsRaw = flags.args ?? positional[2] ?? "[]";
  const args = typeof argsRaw === "string" ? JSON.parse(argsRaw) : argsRaw;
  const statePath = flags.state;
  const abiPath = flags.abi || input.replace(/\.wat$/, ".abi.json").replace(/\.wasm$/, ".abi.json").replace(/\.ax$/, ".abi.json");
  const ctxRaw = flags.context ?? "{}";
  const ctxFileOrInline = typeof ctxRaw === "string"
    ? (ctxRaw.trim().startsWith("{") || ctxRaw.trim().startsWith("[") ? JSON.parse(ctxRaw) : JSON.parse(fs.readFileSync(ctxRaw, "utf8")))
    : ctxRaw;
  const ctx = { ...ctxFileOrInline, ...ctxFromFlags(flags) };
  const receipt = await runOne(input, methodSpec, args, statePath, abiPath, ctx, flags, flags.quiet === "true");
  if (flags.out) fs.writeFileSync(flags.out, JSON.stringify(receipt, null, 2));
  console.log(JSON.stringify(receipt, null, 2));
  if (!receipt.ok) process.exit(1);
}

if (require.main === module) {
  main().catch((e) => {
    const msg = e && e.message ? e.message : String(e);
    console.error(JSON.stringify({ ok: false, error: msg }));
    process.exit(1);
  });
}

// Minimal testability seam (M1-C Phase 3): exposes actual runtime env without
// changing CLI behavior.
module.exports = { buildImportObject };
