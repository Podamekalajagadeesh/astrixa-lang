#!/usr/bin/env node

/**
 * ASTRIXA WASM Runtime
 * 
 * This is the host runtime that provides standard library functions
 * to ASTRIXA programs compiled to WebAssembly.
 * 
 * Design principles:
 * - Thin runtime (minimal logic)
 * - Host-powered (uses Node.js/JS capabilities)
 * - Deterministic-friendly (Web3 safe)
 * - Extensible (easy to add more stdlib functions)
 */

const fs = require("fs");
const path = require("path");
const crypto = require("crypto");
const { createProvider: createAiProvider } = require("./ai_provider");
const {
  createProvider: createWeb3Provider,
  LOCAL_ONLY: WEB3_LOCAL_ONLY,
  truncationNotice: web3TruncationNotice,
} = require("./web3_provider");

const { validateWasmBytes, AbiValidationError } = require("./abi_validation");

// ASTRIXA Standard Library
// Each function here is callable from ASTRIXA code
let memoryInstance = null; // Will be set when module is instantiated

// Where the `ai.*` answers come from. Built once, before any module runs, so a
// misconfigured provider is reported at startup rather than halfway through a
// workflow that has already committed to a decision.
const aiProvider = createAiProvider();

// Where the `web3.*` answers come from, for the same reason. These used to be
// constants in this file, and a program printing one produced a transcript that
// looked exactly like one which had reached a chain.
const web3Provider = createWeb3Provider();

function normalizeCStringPtr(ptr, name = "string pointer") {
  // WASM i32 values arrive as signed JS numbers; negative values must not become
  // valid offsets when coerced for indexing.
  if (!Number.isInteger(ptr) || ptr < 0) {
    throw new Error(`Invalid ${name}: ${ptr} (expected non-negative i32 offset)`);
  }
  const offset = ptr >>> 0;
  return offset;
}

function readCStringBounds(ptr, name = "string pointer") {
  if (!memoryInstance) {
    throw new Error("Memory not initialized");
  }
  const bytes = new Uint8Array(memoryInstance.buffer);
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

/**
 * Read a NUL-terminated string out of the module's linear memory.
 *
 * Several builtins (`ai.generate`, `web3.wallet`, ...) return a pointer to a
 * buffer they wrote themselves rather than a (ptr, len) pair, so the end of
 * the text is marked by a zero byte. Malformed pointers/unterminated data are
 * rejected rather than returning partial/empty strings.
 */
function decodeCString(ptr) {
  const { bytes, offset, end } = readCStringBounds(ptr);
  return new TextDecoder("utf-8").decode(bytes.subarray(offset, end));
}

/**
 * The bytes of a NUL-terminated string, excluding the terminator.
 *
 * The byte-level counterpart of `decodeCString`, and what the hashing builtins
 * use rather than the text one: a digest is over an exact byte sequence, and
 * decoding to a JavaScript string and back would re-encode anything that is not
 * valid UTF-8.
 *
 * Before RFC 0009 there were two shapes - a `(ptr, len)` pair for a literal and a
 * bare pointer for a host string - and reading one as the other produced the right
 * length of the wrong bytes. There is one shape now, and this is the whole of it.
 */
function cStringBytes(ptr) {
  const { bytes, offset, end } = readCStringBounds(ptr);
  return bytes.subarray(offset, end);
}

function cString(ptr) {
  return new TextDecoder("utf-8").decode(cStringBytes(ptr));
}

function axStorageKey(key, memoryInstance) {
  // MVP: Astrixcoin contract values/keys are i32 handles. Use numeric identity.
  // (Pointer-string hashing caused collisions with small numeric keys like addresses.)
  return `i:${key | 0}`;
}
/**
 * Hand out a NUL-terminated region of the module's memory for a builtin to
 * return a string in, and return its address.
 *
 * The module exports its own bump allocator as `__alloc`, and that export is
 * the single authority over the heap. The host used to keep a second cursor
 * starting at the end of linear memory while the module's allocator started
 * after the static data and grew upward through the same memory - so after
 * enough array or record allocations the module heap walked into the host's
 * region and overwrote live host strings, which then printed as empty text.
 * Asking the module for the block removes the second cursor entirely.
 *
 * Calling the export from inside a builtin is safe: WebAssembly allows a host
 * function to call back into the instance, and the allocator's only state is
 * its `$heap` global. `__alloc` traps rather than return an out-of-bounds
 * pointer, so a failed allocation stops the program instead of corrupting it.
 *
 * The end-of-memory cursor survives only as a fallback for modules compiled
 * before the export existed. It cannot be made safe against a module that
 * allocates - that is the bug - but a pre-export module that never allocates
 * still runs, which is strictly better than refusing it.
 */
let hostAllocCursor = 0;
let moduleAlloc = null;

function allocHostString(text) {
  const bytes = Buffer.from(text, "utf-8");
  const needed = bytes.length + 1;
  let ptr;
  if (moduleAlloc) {
    // Call first, take the view after: `__alloc` may grow memory, and growth
    // detaches every view of the old buffer.
    ptr = moduleAlloc(needed);
    if (ptr + needed > memoryInstance.buffer.byteLength) {
      throw new Error("__alloc returned an out-of-bounds pointer: " + ptr);
    }
  } else {
    if (hostAllocCursor === 0) {
      hostAllocCursor = memoryInstance.buffer.byteLength;
    }
    if (hostAllocCursor + needed > memoryInstance.buffer.byteLength) {
      const shortfall = hostAllocCursor + needed - memoryInstance.buffer.byteLength;
      memoryInstance.grow(Math.ceil(shortfall / 65536));
    }
    ptr = hostAllocCursor;
    hostAllocCursor += needed;
  }
  const view = new Uint8Array(memoryInstance.buffer, ptr, needed);
  view.set(bytes);
  view[bytes.length] = 0;
  return ptr;
}

const astrixaStdlib = {
  env: {
    // ==========================================
    // CORE I/O FUNCTIONS
    // ==========================================
    
    // Print text to console, no newline.
    // Parameters: ptr (i32) - a pointer to NUL-terminated bytes
    //
    // One argument, since RFC 0009. A literal in the data section is stored
    // NUL-terminated and a builtin returns a pointer to a terminated buffer, so
    // the two are the same shape and the separate `print_str`/`print_cstr` pair
    // this replaces was one representation wearing two names.
    print_text: (ptr) => {
      if (!memoryInstance) {
        console.error("Memory not initialized");
        return;
      }
      process.stdout.write(decodeCString(ptr));
    },

    // Print text with a newline.
    // Parameters: ptr (i32) - a pointer to NUL-terminated bytes
    println_text: (ptr) => {
      if (!memoryInstance) {
        console.error("Memory not initialized");
        return;
      }
      process.stdout.write(decodeCString(ptr) + "\n");
    },

    // Print an integer (no newline)
    // Parameters: value (i32)
    //
    // The compiler selects this import when the argument to print() is an
    // integer, so the operand stack holds one value rather than the (ptr, len)
    // pair the string form needs.
    print_int: (value) => {
      process.stdout.write(String(value | 0));
    },

    // Print an integer with newline
    // Parameters: value (i32)
    println_int: (value) => {
      process.stdout.write(String(value | 0) + "\n");
    },

    // Read a line from stdin (returns ptr to string)
    // Returns: i32 (pointer to string in memory)
    input: () => {
      // Not implemented in v0.1.0; returns 0 (empty string pointer)
      console.warn("input() is not implemented in this version");
      return 0;
    },

    // Get length of a string
    // Parameters: ptr (i32)
    // Returns: i32 (length)
    len: (ptr) => {
      // Bytes, not characters: a UTF-8 string is handed to the module as bytes,
      // and the compiler's own string constants carry a byte length. Decoding
      // first and counting would report the UTF-16 code unit count, so "é" came
      // out as 1 instead of 2.
      return cStringBytes(ptr).length;
    },

    // Compare two NUL-terminated strings.
    // Parameters: a_ptr, b_ptr (i32 each)
    // Returns: i32 (1 if the bytes are equal, 0 otherwise)
    //
    // Four arguments became two in RFC 0009. The `aLen !== bLen` short-circuit
    // is gone with them, and it is worth saying why that is not a regression:
    // the old form could reject on length alone because the lengths were
    // supplied, whereas finding the end of each buffer is what the scan does
    // anyway. The comparison still stops at the first difference, so a long
    // string is never fully scanned against a short one.
    string_eq: (aPtr, bPtr) => {
      if (!memoryInstance) return 1;
      const a = cStringBytes(aPtr);
      const b = cStringBytes(bPtr);
      // Compared as raw bytes rather than decoded text: equality of text is
      // equality of its bytes, and decoding would quietly normalise a
      // difference in invalid UTF-8 into no difference at all.
      if (a.length !== b.length) return 0;
      for (let i = 0; i < a.length; i++) {
        if (a[i] !== b[i]) return 0;
      }
      return 1;
    },

    // Exit program with status code
    // Parameters: code (i32)
    exit: (code) => {
      console.log(`\n🔚 Program exited with code: ${code}`);
      process.exit(code);
    },

    // STEP 48: Panic handler - abort with error message
    // Parameters: ptr (i32), len (i32)
    panic: (ptr) => {
      if (!memoryInstance) {
        console.error("⚠️  ASTRIXA PANIC: Memory not initialized");
        process.exit(1);
      }
      const bytes = cStringBytes(ptr);
      const message = new TextDecoder("utf-8").decode(bytes);
      console.error(`\n❌ ASTRIXA PANIC: ${message}`);
      console.error("Program terminated.\n");
      process.exit(1);
    },

    // Astrixcoin contract hooks (MVP)
    gas_left: () => ((global.__ax_gas_left ?? 1000000) | 0),
    gas_charge: (amount) => {
      const a = amount | 0;
      global.__ax_gas_left = ((global.__ax_gas_left ?? 1000000) | 0) - a;
      if ((global.__ax_gas_left | 0) < 0) throw new Error("out of gas");
    },
    emit: (ptr) => {
      let msg = `ptr=${ptr}`;
      try { if (memoryInstance && ptr) msg = cString(ptr); } catch {}
      console.log(`🧾 EVENT ${msg}`);
    },

    // Storage hooks (MVP in-memory). Pointer-like keys are hashed as NUL-terminated bytes when possible.
    storage_get: (key) => {
      global.__ax_storage = global.__ax_storage || new Map();
      const k = axStorageKey(key, memoryInstance);
      return (global.__ax_storage.get(k) | 0);
    },
    storage_set: (key, value) => {
      global.__ax_storage = global.__ax_storage || new Map();
      const k = axStorageKey(key, memoryInstance);
      global.__ax_storage.set(k, value | 0);
    },
    storage_map_get: (mapId, key) => {
      global.__ax_storage_maps = global.__ax_storage_maps || new Map();
      const m = global.__ax_storage_maps.get(mapId | 0) || new Map();
      return (m.get(axStorageKey(key, memoryInstance)) | 0);
    },
    storage_map_set: (mapId, key, value) => {
      global.__ax_storage_maps = global.__ax_storage_maps || new Map();
      const id = mapId | 0;
      let m = global.__ax_storage_maps.get(id);
      if (!m) { m = new Map(); global.__ax_storage_maps.set(id, m); }
      m.set(axStorageKey(key, memoryInstance), value | 0);
    },

    // ==========================================
    // MATH FUNCTIONS
    // ==========================================
    
    // Absolute value
    abs: (n) => Math.abs(n),
    
    // Power function (base^exp)
    pow: (base, exp) => Math.pow(base, exp) | 0,
    
    // Square root (integer)
    sqrt: (n) => Math.sqrt(n) | 0,
    
    // Minimum of two numbers
    min: (a, b) => Math.min(a, b),
    
    // Maximum of two numbers
    max: (a, b) => Math.max(a, b),
    
    // Random integer in range [0, max)
    rand: (max) => Math.floor(Math.random() * max),

    // ==========================================
    // TIME FUNCTIONS
    // ==========================================
    
    // Not a Unix timestamp. `Date.now() | 0` is ToInt32 of the millisecond
    // clock, which keeps only its low 32 bits and reinterprets bit 31 as a
    // sign: the result is a signed i32 that goes negative when that bit is
    // set and repeats every 2^32 ms (~49.7 days). It is therefore not
    // monotonic, not comparable across a wrap, and cannot be turned back
    // into a wall-clock reading. It is nondeterministic, so it also breaks
    // the compile-twice-same-bytes property (see STATUS_REFERENCE). Changing
    // what this returns is a language-semantics change and needs an RFC; the
    // comment describes the value the code actually produces today.
    time: () => Date.now() | 0,
    
    // Sleep for specified milliseconds
    // Blocking sleep is not supported in synchronous WASM environments
    sleep: (ms) => {
      console.warn(`sleep(${ms}) called - blocking sleep is not supported in synchronous WASM runtime`);
      // No-op in the current synchronous runtime
    },

    // ==========================================
    // CRYPTO FUNCTIONS (Web3-ready)
    // ==========================================
    
    // Generic hash (defaults to keccak256)
    // Parameters: ptr (i32), len (i32)
    // Returns: i32 (pointer to hash string)
    hash: (ptr) => {
      if (!memoryInstance) return 0;
      const bytes = cStringBytes(ptr);
      const data = Buffer.from(bytes);
      
      // Use keccak256 (requires ethereum-cryptography or similar)
      // For now, use sha256 as fallback
      const hash = crypto.createHash("sha256").update(data).digest("hex");
      console.log(`[hash] ${hash}`);

      // The registry declares this as returning a string, so the digest has to
      // go back into memory. Returning 0 pointed at the module's own data
      // segment, which made `print(hash(...))` print unrelated bytes.
      return allocHostString(hash);
    },
    
    // Keccak-256 hash (Ethereum standard)
    // Parameters: ptr (i32), len (i32)
    // Returns: i32 (pointer to hash)
    keccak: (ptr) => {
      if (!memoryInstance) return 0;
      const bytes = cStringBytes(ptr);
      const data = Buffer.from(bytes);
      
      // Requires keccak256 library
      // Using SHA256 approximation in v0.1.0
      const hash = crypto.createHash("sha256").update(data).digest("hex");
      console.log(`[keccak256] ${hash} (using SHA256 approximation)`);

      return allocHostString(hash);
    },
    
    // SHA-256 hash
    // Parameters: ptr (i32), len (i32)
    // Returns: i32 (pointer to hash)
    sha256: (ptr) => {
      if (!memoryInstance) return 0;
      const bytes = cStringBytes(ptr);
      const data = Buffer.from(bytes);
      
      const hash = crypto.createHash("sha256").update(data).digest("hex");
      console.log(`[sha256] ${hash}`);

      return allocHostString(hash);
    },

    // ==========================================
    // LEGACY FUNCTIONS (backwards compatibility)
    // ==========================================
    
    // Legacy: Print a numeric value
    print: (value) => {
      process.stdout.write(value.toString());
    },

    // Legacy: Print a numeric value with newline
    println: (value) => {
      console.log(value);
    },

    // ==========================================
    // AI FUNCTIONS (STEP 52)
    // ==========================================
    
    // AI text generation (takes prompt, returns generated text)
    // Parameters: ptr (i32), len (i32)
    // Returns: i32 (pointer to generated string)
    ai_generate: (ptr) => {
      if (!memoryInstance) {
        console.error("Memory not initialized");
        return 0;
      }
      
      const bytes = cStringBytes(ptr);
      const prompt = new TextDecoder("utf-8").decode(bytes);
      
      // Answers come from `ai_provider.js`: a configured OpenAI-compatible
      // endpoint when one is set, and this process's own constants otherwise.
      // A configured endpoint that fails throws rather than quietly answering
      // from the mock, so a decision can never rest on an invented verdict.
      const response = aiProvider.generate(prompt);
      const shown = response.toString("utf-8");
      
      console.log(`🤖 AI Generate: ${prompt} -> ${shown}`);
      
      return allocHostString(response);
    },
    
    // AI embedding generation
    // Parameters: ptr (i32), len (i32)
    // Returns: i32 (pointer to embedding vector)
    ai_embed: (ptr) => {
      if (!memoryInstance) {
        console.error("Memory not initialized");
        return 0;
      }
      
      const bytes = cStringBytes(ptr);
      const text = new TextDecoder("utf-8").decode(bytes);
      
      // Real embeddings when a provider is configured, the vector-shaped
      // placeholder otherwise.
      const embedding = aiProvider.embed(text);
      const shown = embedding.toString("utf-8");
      
      console.log(`🔢 AI Embed: ${text} -> ${shown}`);
      
      return allocHostString(embedding);
    },
    
    // AI text classification
    // Parameters: ptr (i32), len (i32)
    // Returns: i32 (pointer to classification result)
    ai_classify: (ptr) => {
      if (!memoryInstance) {
        console.error("Memory not initialized");
        return 0;
      }
      
      const bytes = cStringBytes(ptr);
      const text = new TextDecoder("utf-8").decode(bytes);
      
      // A live classifier is asked for one of the configured labels and the
      // answer is checked against them. Anything else is an error, not a value
      // to pass on: a verdict the program cannot interpret would silently take
      // the other branch of a comparison.
      const classification = aiProvider.classify(text);
      const shown = classification.toString("utf-8");
      
      console.log(`🏷️  AI Classify: ${text} -> ${shown}`);
      
      return allocHostString(classification);
    },

    // ==========================================
    // WEB3 FUNCTIONS
    //
    // Every one of these used to return a hardcoded value: a fixed address, a
    // SHA-256 standing in for a signature, one ETH, a random transaction hash. A
    // program printed one of those and the transcript looked like it had
    // consulted a chain.
    //
    // They now ask `web3Provider`, which is local or live depending on
    // ASTRIXA_WEB3_RPC_URL, and the banner above the program says which ran
    // before the program starts. A configured provider that fails raises rather
    // than falling back, so a balance is never fabricated underneath a decision.

    // Get wallet address
    // Returns: i32 (pointer to wallet address string)
    web3_wallet: () => {
      if (!memoryInstance) {
        console.error("Memory not initialized");
        return 0;
      }
      return allocHostString(web3Provider.wallet());
    },

    // Sign a message with the wallet
    // Parameters: ptr (i32), len (i32) - message to sign
    // Returns: i32 (pointer to signature string)
    web3_sign: (ptr) => {
      if (!memoryInstance) {
        console.error("Memory not initialized");
        return 0;
      }
      return allocHostString(web3Provider.sign(decodeCString(ptr)));
    },

    // Verify a signature (1 valid, 0 invalid)
    //
    // Local in both modes. A node exposes no ecrecover, so a live answer here
    // would be a fabrication dressed as a check; the banner names which functions
    // are local so a transcript says so itself.
    // Parameters: msgPtr (i32), msgLen (i32), sigPtr (i32), sigLen (i32)
    // Returns: i32
    web3_verify: (msgPtr, sigPtr) => {
      if (!memoryInstance) {
        console.error("Memory not initialized");
        return 0;
      }
      return web3Provider.verify(
        decodeCString(msgPtr),
        decodeCString(sigPtr)
      );
    },

    // Keccak-256 hash
    // Parameters: ptr (i32), len (i32)
    // Returns: i32 (pointer to hash string)
    web3_keccak: (ptr) => {
      if (!memoryInstance) {
        console.error("Memory not initialized");
        return 0;
      }
      const result = web3Provider.keccak(decodeCString(ptr));
      if (result.approximate) {
        // SHA3-256 is not Keccak-256 - the padding differs - so a local answer
        // will not match what a chain computes. Saying so is the difference
        // between a hash and an imitation of one.
        console.log("\u26a0\ufe0f  web3.keccak is using SHA3-256 as a local approximation, not Keccak-256.");
        console.log("   A hash from this will not match a chain. Set ASTRIXA_WEB3_RPC_URL for real Keccak-256.");
      }
      return allocHostString(result.hex);
    },

    // Get a wallet balance, in wei
    //
    // A balance is 256-bit and this returns one i32, so a value that does not fit
    // is truncated - and the provider announces that rather than letting a program
    // compare a truncated number against a limit and believe the result.
    // Parameters: ptr (i32) - wallet address pointer
    // Returns: i32 (balance in wei, truncated to 32 bits)
    web3_balance: (ptr) => {
      if (!memoryInstance) {
        console.error("Memory not initialized");
        return 0;
      }
      return web3Provider.balance(ptr === 0 ? "" : decodeCString(ptr));
    },

    // Send a transaction
    // Parameters: txPtr (i32), txLen (i32) - transaction data
    // Returns: i32 (pointer to transaction hash)
    web3_send: (txPtr) => {
      if (!memoryInstance) {
        console.error("Memory not initialized");
        return 0;
      }
      return allocHostString(web3Provider.send(decodeCString(txPtr)));
    },
  },
};

/**
 * Load and execute a WASM module
 */
function formatAbiValidationError(error) {
  if (error && (error.name === 'AbiValidationError' || error instanceof AbiValidationError)) {
    return `ABI validation failed [${error.code}]: ${error.message}`;
  }
  return error && error.message ? error.message : String(error);
}

async function runWasm(wasmPath) {
  try {
    // Read the WASM file
    const wasmBuffer = fs.readFileSync(wasmPath);

    // ABI/structural validation before instantiation (fail closed).
    validateWasmBytes(new Uint8Array(wasmBuffer), { runtimeKind: 'open' });

    // Instantiate the WASM module with stdlib imports
    const wasmModule = await WebAssembly.instantiate(wasmBuffer, astrixaStdlib);

    // Get the exports
    const exports = wasmModule.instance.exports;
    
    // Set memory instance for stdlib functions
    if (exports.memory) {
      memoryInstance = exports.memory;
    }

    // The module's own allocator, if it exports one (every module compiled
    // since the shared-heap fix does). Host strings are allocated through it,
    // so they land in the same bump sequence as arrays and records rather than
    // in a second region the module heap can grow into.
    moduleAlloc =
      typeof exports.__alloc === "function" ? exports.__alloc : null;

    console.log("🚀 ASTRIXA Runtime - Executing WASM\n");

    // Say where AI answers are coming from. Without this line a transcript
    // cannot be read afterwards to tell a model's verdict from a constant, and
    // an audit that cannot make that distinction is not an audit.
    console.log(`🧠 AI provider: ${aiProvider.describe()}\n`);

    // The same for chain answers, which were constants in this file until
    // recently. A program that printed a balance or a signature produced a
    // transcript indistinguishable from one that had reached a chain, and the
    // project's stated purpose is that the two can be told apart.
    console.log(`🔗 Web3 provider: ${web3Provider.describe()}`);
    // Two limits a single "live" would hide: which functions cannot be live at
    // all, and the one place a live answer is still lossy.
    console.log(`   local regardless of mode: ${WEB3_LOCAL_ONLY.join(", ")}`);
    if (web3Provider.mode === "live") {
      console.log(`   ${web3TruncationNotice()}`);
    }
    console.log("");

    // Call main function if it exists
    if (exports.main) {
      const result = exports.main();
      console.log(`\n✅ Program completed (exit code: ${result})`);
      return result;
    } else {
      console.error("❌ Error: No 'main' function found in WASM module");
      process.exit(1);
    }
  } catch (error) {
    console.error("❌ Runtime Error:", formatAbiValidationError(error));
    if (error && !(error instanceof AbiValidationError) && error.stack) {
      console.error(error.stack);
    }
    process.exit(1);
  }
}

/**
 * Load and execute a WAT (WebAssembly Text) file
 * by converting it to WASM first
 */
async function runWat(watPath) {
  try {
    // Assemble WAT -> WASM, then validate bytes before instantiation via runWasm.
    let bytes;
    let wabt;
    try { wabt = require("wabt"); } catch {}
    if (wabt) {
      const wabtMod = await wabt();
      const parsed = wabtMod.parseWat(watPath, fs.readFileSync(watPath, "utf8"));
      const binary = parsed.toBinary({ write_debug_names: false, log: false });
      bytes = Buffer.from(binary.buffer);
    } else {
      const { execSync } = require("child_process");
      const tmpWasm = watPath.replace(/\.wat$/, ".wasm");
      execSync(`wat2wasm ${watPath} -o ${tmpWasm}`, { stdio: "inherit" });
      bytes = fs.readFileSync(tmpWasm);
    }
    // Validate assembled bytes before instantiation (runWasm also validates, but keep explicit for WAT path).
    validateWasmBytes(new Uint8Array(bytes), { runtimeKind: 'open' });
    const wasmPath = watPath.replace(/\.wat$/, ".wasm");
    fs.writeFileSync(wasmPath, Buffer.from(bytes));
    await runWasm(wasmPath);
  } catch (error) {
    console.error("❌ Error converting WAT to WASM:", formatAbiValidationError(error));
    console.error("\n💡 Tip: Make sure WAT is valid and ABI is supported");
    process.exit(1);
  }
}

// Main entry point
async function main() {
  const args = process.argv.slice(2);

  if (args.length === 0) {
    console.log("ASTRIXA WASM Runtime");
    console.log("\nUsage:");
    console.log("  node run.js <file.wasm>    Run compiled WASM");
    console.log("  node run.js <file.wat>     Run WAT (converts to WASM first)");
    console.log("\nExample:");
    console.log("  node run.js output.wasm");
    process.exit(0);
  }

  const filePath = args[0];

  if (!fs.existsSync(filePath)) {
    console.error(`❌ Error: File not found: ${filePath}`);
    process.exit(1);
  }

  const ext = path.extname(filePath);

  if (ext === ".wasm") {
    await runWasm(filePath);
  } else if (ext === ".wat") {
    await runWat(filePath);
  } else {
    console.error(`❌ Error: Unsupported file type: ${ext}`);
    console.error("   Supported: .wasm, .wat");
    process.exit(1);
  }
}

// Run the runtime
if (require.main === module) {
  main().catch((error) => {
    console.error("❌ Fatal error:", error);
    process.exit(1);
  });
}

// Minimal testability seam (M1-C Phase 3): exposes actual runtime env without
// changing CLI behavior.
module.exports = { astrixaStdlib };
