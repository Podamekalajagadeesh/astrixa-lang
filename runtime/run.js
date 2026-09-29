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

/**
 * Read a NUL-terminated string out of the module's linear memory.
 *
 * Several builtins (`ai.generate`, `web3.wallet`, ...) return a pointer to a
 * buffer they wrote themselves rather than a (ptr, len) pair, so the end of
 * the text is marked by a zero byte. The bound is checked before the byte is
 * read: past the end of a WebAssembly.Memory, indexing yields `undefined`
 * rather than throwing, so a missing terminator would otherwise spin until the
 * index check failed instead of stopping at the buffer.
 */
function decodeCString(ptr) {
  if (!memoryInstance) return "";
  const bytes = new Uint8Array(memoryInstance.buffer);
  let end = ptr;
  while (end < bytes.length && bytes[end] !== 0) {
    end++;
  }
  return new TextDecoder("utf-8").decode(bytes.subarray(ptr, end));
}

/**
 * Read `len` bytes at `ptr` as text.
 *
 * The other shape a string arrives in. A string *literal* is a `(ptr, len)` pair
 * in the module's data section, while a string the host handed back is a bare
 * NUL-terminated pointer. Which one a builtin gets depends on what the program
 * passed, and reading it as the wrong shape yields the right length of the wrong
 * bytes.
 */
function decodeString(ptr, len) {
  if (!memoryInstance) return "";
  const bytes = new Uint8Array(memoryInstance.buffer, ptr, len);
  return new TextDecoder("utf-8").decode(bytes);
}

/**
 * Hand out a NUL-terminated region of the module's memory for a builtin to
 * return a string in, and return its address.
 *
 * The compiler's allocator owns the low addresses, so this starts at the end of
 * the first page and grows the memory as needed. A cursor rather than a fixed
 * offset per builtin: with fixed offsets a second call to the same builtin
 * overwrote the first call's result, and a result too large for the page was
 * silently dropped while its address was still returned.
 */
let hostAllocCursor = 65536;

function allocHostString(text) {
  const bytes = Buffer.from(text, "utf-8");
  const needed = bytes.length + 1;
  if (hostAllocCursor + needed > memoryInstance.buffer.byteLength) {
    const shortfall = hostAllocCursor + needed - memoryInstance.buffer.byteLength;
    memoryInstance.grow(Math.ceil(shortfall / 65536));
  }
  const ptr = hostAllocCursor;
  new Uint8Array(memoryInstance.buffer, ptr, needed).set(bytes);
  new Uint8Array(memoryInstance.buffer, ptr + bytes.length, 1)[0] = 0;
  hostAllocCursor += needed;
  return ptr;
}

const astrixaStdlib = {
  env: {
    // ==========================================
    // CORE I/O FUNCTIONS
    // ==========================================
    
    // Print a string to console (no newline)
    // Parameters: ptr (i32), len (i32)
    print_str: (ptr, len) => {
      if (!memoryInstance) {
        console.error("Memory not initialized");
        return;
      }
      const bytes = new Uint8Array(memoryInstance.buffer, ptr, len);
      const text = new TextDecoder("utf-8").decode(bytes);
      process.stdout.write(text);
    },

    // Print a string with newline
    // Parameters: ptr (i32), len (i32)
    println_str: (ptr, len) => {
      if (!memoryInstance) {
        console.error("Memory not initialized");
        return;
      }
      const bytes = new Uint8Array(memoryInstance.buffer, ptr, len);
      const text = new TextDecoder("utf-8").decode(bytes);
      console.log(text);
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

    // Print a string the host itself produced, given only a pointer.
    // Parameters: ptr (i32)
    //
    // AI and Web3 builtins (`ai.generate`, `web3.wallet`, ...) write their
    // result into linear memory and return its address; there is no length to
    // go with it, so the buffer is NUL-terminated. This is the same
    // convention `len` below already assumes when measuring a host string.
    print_cstr: (ptr) => {
      if (!memoryInstance) {
        console.error("Memory not initialized");
        return;
      }
      process.stdout.write(decodeCString(ptr));
    },

    println_cstr: (ptr) => {
      if (!memoryInstance) {
        console.error("Memory not initialized");
        return;
      }
      process.stdout.write(decodeCString(ptr) + "\n");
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
      if (!memoryInstance) return 0;
      if (ptr < 0 || ptr >= memoryInstance.buffer.byteLength) return 0;
      // Bytes, not characters: a UTF-8 string is handed to the module as bytes,
      // and the compiler's own string constants carry a byte length. Decoding
      // first and counting would report the UTF-16 code unit count, so "é" came
      // out as 1 instead of 2.
      const bytes = new Uint8Array(memoryInstance.buffer);
      let end = ptr;
      while (end < bytes.length && bytes[end] !== 0) {
        end++;
      }
      return end - ptr;
    },

    // Compare two (ptr, len) pairs of text.
    // Parameters: a_ptr, a_len, b_ptr, b_len (i32 each)
    // Returns: i32 (1 if the bytes are equal, 0 otherwise)
    string_eq: (aPtr, aLen, bPtr, bLen) => {
      // Unequal lengths cannot be equal. This also keeps a long string from
      // being scanned against a short one.
      if (aLen !== bLen) return 0;
      if (!memoryInstance) return 1;
      const bytes = new Uint8Array(memoryInstance.buffer);
      // Compared as raw bytes rather than decoded text: a slice reaching past
      // the end of memory would be an out-of-bounds view, and equality of text
      // is equality of its bytes.
      for (let i = 0; i < aLen; i++) {
        const a = bytes[aPtr + i];
        const b = bytes[bPtr + i];
        if (a === undefined || b === undefined || a !== b) return 0;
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
    panic: (ptr, len) => {
      if (!memoryInstance) {
        console.error("⚠️  ASTRIXA PANIC: Memory not initialized");
        process.exit(1);
      }
      const bytes = new Uint8Array(memoryInstance.buffer, ptr, len);
      const message = new TextDecoder("utf-8").decode(bytes);
      console.error(`\n❌ ASTRIXA PANIC: ${message}`);
      console.error("Program terminated.\n");
      process.exit(1);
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
    
    // Current Unix timestamp in milliseconds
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
    hash: (ptr, len) => {
      if (!memoryInstance) return 0;
      const bytes = new Uint8Array(memoryInstance.buffer, ptr, len);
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
    keccak: (ptr, len) => {
      if (!memoryInstance) return 0;
      const bytes = new Uint8Array(memoryInstance.buffer, ptr, len);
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
    sha256: (ptr, len) => {
      if (!memoryInstance) return 0;
      const bytes = new Uint8Array(memoryInstance.buffer, ptr, len);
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
    ai_generate: (ptr, len) => {
      if (!memoryInstance) {
        console.error("Memory not initialized");
        return 0;
      }
      
      const bytes = new Uint8Array(memoryInstance.buffer, ptr, len);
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
    ai_embed: (ptr, len) => {
      if (!memoryInstance) {
        console.error("Memory not initialized");
        return 0;
      }
      
      const bytes = new Uint8Array(memoryInstance.buffer, ptr, len);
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
    ai_classify: (ptr, len) => {
      if (!memoryInstance) {
        console.error("Memory not initialized");
        return 0;
      }
      
      const bytes = new Uint8Array(memoryInstance.buffer, ptr, len);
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
    web3_sign: (ptr, len) => {
      if (!memoryInstance) {
        console.error("Memory not initialized");
        return 0;
      }
      return allocHostString(web3Provider.sign(decodeString(ptr, len)));
    },

    // Verify a signature (1 valid, 0 invalid)
    //
    // Local in both modes. A node exposes no ecrecover, so a live answer here
    // would be a fabrication dressed as a check; the banner names which functions
    // are local so a transcript says so itself.
    // Parameters: msgPtr (i32), msgLen (i32), sigPtr (i32), sigLen (i32)
    // Returns: i32
    web3_verify: (msgPtr, msgLen, sigPtr, sigLen) => {
      if (!memoryInstance) {
        console.error("Memory not initialized");
        return 0;
      }
      return web3Provider.verify(
        decodeString(msgPtr, msgLen),
        decodeString(sigPtr, sigLen)
      );
    },

    // Keccak-256 hash
    // Parameters: ptr (i32), len (i32)
    // Returns: i32 (pointer to hash string)
    web3_keccak: (ptr, len) => {
      if (!memoryInstance) {
        console.error("Memory not initialized");
        return 0;
      }
      const result = web3Provider.keccak(decodeString(ptr, len));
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
    web3_send: (txPtr, txLen) => {
      if (!memoryInstance) {
        console.error("Memory not initialized");
        return 0;
      }
      return allocHostString(web3Provider.send(decodeString(txPtr, txLen)));
    },
  },
};

/**
 * Load and execute a WASM module
 */
async function runWasm(wasmPath) {
  try {
    // Read the WASM file
    const wasmBuffer = fs.readFileSync(wasmPath);

    // Instantiate the WASM module with stdlib imports
    const wasmModule = await WebAssembly.instantiate(wasmBuffer, astrixaStdlib);

    // Get the exports
    const exports = wasmModule.instance.exports;
    
    // Set memory instance for stdlib functions
    if (exports.memory) {
      memoryInstance = exports.memory;
    }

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
    console.error("❌ Runtime Error:", error.message);
    if (error.stack) {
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
    // For WAT files, we need to convert them to WASM first
    // This requires the 'wat2wasm' tool from WABT
    const { execSync } = require("child_process");
    
    const wasmPath = watPath.replace(/\.wat$/, ".wasm");
    
    console.log("🔧 Converting WAT to WASM...");
    execSync(`wat2wasm ${watPath} -o ${wasmPath}`, { stdio: "inherit" });
    
    await runWasm(wasmPath);
  } catch (error) {
    console.error("❌ Error converting WAT to WASM:", error.message);
    console.error("\n💡 Tip: Make sure 'wat2wasm' is installed (from WABT toolkit)");
    console.error("   Install: npm install -g wabt");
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
main().catch((error) => {
  console.error("❌ Fatal error:", error);
  process.exit(1);
});
