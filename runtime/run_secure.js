#!/usr/bin/env node

/**
 * ASTRIXA WASM Runtime with Capability-Based Security
 * 
 * Design principles:
 * - Thin runtime (minimal logic)
 * - Host-powered (uses Node.js/JS capabilities)
 * - Secure by default (capability system)
 * - Default-deny (all operations blocked unless explicitly allowed)
 * - Extensible (easy to add more stdlib functions)
 * 
 * Security Model:
 * - Each module has a set of capabilities
 * - Operations check capabilities before executing
 * - Any denied operation throws a SecurityError
 * - Memory access is sandboxed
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

// ============================================================
// CAPABILITY SYSTEM
// ============================================================

/**
 * Capability flags - what operations are allowed
 */
const Capabilities = {
  // I/O
  IO_PRINT: "io.print",
  IO_INPUT: "io.input",
  
  // File System
  FS_READ: "fs.read",
  FS_WRITE: "fs.write",
  FS_DELETE: "fs.delete",
  FS_STAT: "fs.stat",
  
  // Network
  NET_CONNECT: "net.connect",
  NET_LISTEN: "net.listen",
  NET_HTTP: "net.http",
  
  // Process
  PROCESS_EXIT: "process.exit",
  PROCESS_EXEC: "process.exec",
  
  // Crypto
  CRYPTO_SIGN: "crypto.sign",
  CRYPTO_VERIFY: "crypto.verify",

  // Web3
  WEB3: "web3",
  
  // Memory
  MEM_UNSAFE: "mem.unsafe",
};

/**
 * Default capabilities - what's allowed by default
 */
const DEFAULT_CAPABILITIES = new Set([
  Capabilities.IO_PRINT,  // Can print
  // Note: Everything else is DENIED by default
]);

/**
 * Security context - tracks capabilities and enforces checks
 */
class SecurityContext {
  constructor(capabilities = DEFAULT_CAPABILITIES) {
    this.capabilities = new Set(capabilities);
  }
  
  /**
   * Check if a capability is granted
   * @throws {SecurityError} if capability is not granted
   */
  require(capability) {
    if (!this.capabilities.has(capability)) {
      throw new SecurityError(
        `Operation denied: ${capability}`,
        "CAPABILITY_DENIED"
      );
    }
  }
  
  /**
   * Check if a capability is granted (returns boolean)
   */
  has(capability) {
    return this.capabilities.has(capability);
  }
  
  /**
   * Grant additional capabilities
   */
  grant(...caps) {
    caps.forEach(cap => this.capabilities.add(cap));
  }
  
  /**
   * Revoke capabilities
   */
  revoke(...caps) {
    caps.forEach(cap => this.capabilities.delete(cap));
  }
}

/**
 * Custom SecurityError for denied operations
 */
class SecurityError extends Error {
  constructor(message, code = "SECURITY_ERROR") {
    super(message);
    this.name = "SecurityError";
    this.code = code;
  }
}

// ============================================================
// RUNTIME STATE
// ============================================================

let memoryInstance = null;
let securityContext = new SecurityContext();

// Rebuilt for each run, because the capability set is per run. The `ai.*`
// builtins read this when they are called, not when the stdlib table is built.
let aiProvider = null;

/** The Web3 provider, gated on `net.http` for anything live. See buildWeb3Provider. */
let web3Provider = null;

/**
 * Build the AI provider for the current run, authorizing live calls against
 * this run's capabilities.
 *
 * The authorizer is consulted once per request rather than once at
 * construction, so the requirement is attached to the action that needs it
 * rather than to the environment. A program that is handed a live provider but
 * denied `net.http` fails at the call that would have left the machine.
 */
function buildAiProvider() {
  return createAiProvider(process.env, (capability) => {
    if (capability === "net.http") {
      securityContext.require(Capabilities.NET_HTTP);
    }
  });
}

/**
 * The Web3 provider, gated the same way.
 *
 * A live Web3 call leaves the machine exactly as a live AI call does, so it asks
 * for `net.http` at the point of the call rather than at construction. Without
 * the capability a live call is refused and no decision is reported - which is
 * the property that matters here, because the alternative is a balance or a
 * signature invented locally underneath a program that believed it had reached a
 * chain.
 */
function buildWeb3Provider() {
  return createWeb3Provider(process.env, (capability) => {
    if (capability === "net.http") {
      securityContext.require(Capabilities.NET_HTTP);
    }
  });
}

/**
 * Read a NUL-terminated string out of the module's linear memory.
 *
 * Used for the strings the host itself wrote, which are returned as a bare
 * pointer with a zero byte marking the end rather than a (ptr, len) pair.
 */
function decodeCString(ptr) {
  if (!memoryInstance) {
    throw new SecurityError("Memory not initialized");
  }
  if (ptr < 0) {
    throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
  }
  const bytes = new Uint8Array(memoryInstance.buffer);
  let end = ptr;
  while (end < bytes.length && bytes[end] !== 0) {
    end++;
  }
  return new TextDecoder("utf-8").decode(bytes.subarray(ptr, end));
}

/**
 * The bytes of a NUL-terminated string, excluding the terminator.
 *
 * The byte-level counterpart of `decodeCString`, and what the hashing builtins
 * use: a digest is over exact bytes, and decoding to a JavaScript string and back
 * would re-encode anything that is not valid UTF-8.
 *
 * The bounds check is the same one `decodeCString` makes, and it is load-bearing
 * rather than defensive: a module can pass any `i32`, and before RFC 0009 the
 * length argument was checked against the buffer here. A NUL scan is bounded by
 * the buffer by construction, so the only thing left to reject is a pointer
 * outside it.
 */
function cStringBytes(ptr) {
  if (!memoryInstance) {
    throw new SecurityError("Memory not initialized");
  }
  if (ptr < 0 || ptr > memoryInstance.buffer.byteLength) {
    throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
  }
  const bytes = new Uint8Array(memoryInstance.buffer);
  let end = ptr;
  while (end < bytes.length && bytes[end] !== 0) {
    end++;
  }
  return bytes.subarray(ptr, end);
}

function axStorageKey(key, memoryInstance) {
  // MVP: Astrixcoin contract values/keys are i32 handles. Use numeric identity.
  // (Pointer-string hashing caused collisions with small numeric keys like addresses.)
  return `i:${key | 0}`;
}

/**
 * Hand out a NUL-terminated region of the module's memory for the host to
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

function allocHostString(bytes) {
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

// ============================================================
// STDLIB FUNCTIONS WITH SECURITY
// ============================================================

const astrixaStdlib = {
  env: {
    // ==========================================
    // CORE I/O FUNCTIONS
    // ==========================================
    
    // Text reaches the host as one pointer to NUL-terminated bytes. The bounds
    // check is the one the `(ptr, len)` form used to have, expressed against a
    // scan: a module can pass any `i32`, and indexing past the end of a
    // WebAssembly.Memory yields `undefined` rather than throwing.
    print_text: (ptr) => {
      securityContext.require(Capabilities.IO_PRINT);

      if (!memoryInstance) {
        throw new SecurityError("Memory not initialized");
      }
      if (ptr < 0 || ptr > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      process.stdout.write(decodeCString(ptr));
    },

    println_text: (ptr) => {
      securityContext.require(Capabilities.IO_PRINT);

      if (!memoryInstance) {
        throw new SecurityError("Memory not initialized");
      }
      if (ptr < 0 || ptr > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      console.log(decodeCString(ptr));
    },

    // Integers reach the host as a single value, and lowering picks this import
    // from the argument's type.
    print_int: (value) => {
      securityContext.require(Capabilities.IO_PRINT);
      process.stdout.write(String(value | 0));
    },

    println_int: (value) => {
      securityContext.require(Capabilities.IO_PRINT);
      process.stdout.write(String(value | 0) + "\n");
    },

    input: () => {
      securityContext.require(Capabilities.IO_INPUT);
      console.warn("input() not yet implemented");
      return 0;
    },

    len: (ptr) => {
      if (!memoryInstance) return 0;
      if (ptr < 0 || ptr >= memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      
      let len = 0;
      const bytes = new Uint8Array(memoryInstance.buffer);
      while (bytes[ptr + len] !== 0 && ptr + len < bytes.length) {
        len++;
      }
      return len;
    },

    /**
     * string_eq(a_ptr, b_ptr) -> i32
     * Compare two NUL-terminated strings. Returns 1 if equal, 0 otherwise.
     *
     * Four arguments became two in RFC 0009. The `aLen !== bLen` short-circuit
     * went with them, and the bounds check is now against the scan rather than
     * against a supplied length: a module can pass any `i32`, and before this
     * change that length was what bounded the read. `cStringBytes` rejects a
     * pointer outside the buffer, and the scan stops at the end of it, so a
     * comparison still cannot be used to probe memory the module was not given.
     */
    string_eq: (aPtr, bPtr) => {
      if (!memoryInstance) return 1;
      const a = cStringBytes(aPtr);
      const b = cStringBytes(bPtr);
      if (a.length !== b.length) return 0;
      for (let i = 0; i < a.length; i++) {
        if (a[i] !== b[i]) return 0;
      }
      return 1;
    },

    exit: (code) => {
      securityContext.require(Capabilities.PROCESS_EXIT);
      console.log(`\n🔚 Program exited with code: ${code}`);
      process.exit(code);
    },

    panic: (ptr) => {
      if (!memoryInstance) {
        throw new SecurityError("Memory not initialized");
      }
      
      if (ptr < 0 || ptr > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      
      const bytes = cStringBytes(ptr);
      const message = new TextDecoder("utf-8").decode(bytes);
      console.error(`\n❌ ASTRIXA PANIC: ${message}`);
      process.exit(1);
    },

    // Astrixcoin contract hooks (MVP)
    gas_left: () => ((global.__ax_gas_left ?? 1000000) | 0),
    gas_charge: (amount) => {
      const a = amount | 0;
      global.__ax_gas_left = ((global.__ax_gas_left ?? 1000000) | 0) - a;
      if ((global.__ax_gas_left | 0) < 0) throw new Error("out of gas");
    },
    emit: (ptr) => { console.log(`🧾 EVENT ptr=${ptr}`); },
    storage_get: (key) => { global.__ax_storage = global.__ax_storage || new Map(); return (global.__ax_storage.get(key) | 0); },
    storage_set: (key, value) => { global.__ax_storage = global.__ax_storage || new Map(); global.__ax_storage.set(key, value | 0); },
    storage_map_get: (mapId, key) => { global.__ax_storage_maps = global.__ax_storage_maps || new Map(); const m = global.__ax_storage_maps.get(mapId) || new Map(); return (m.get(key) | 0); },
    storage_map_set: (mapId, key, value) => { global.__ax_storage_maps = global.__ax_storage_maps || new Map(); let m = global.__ax_storage_maps.get(mapId); if (!m) { m = new Map(); global.__ax_storage_maps.set(mapId, m); } m.set(key, value | 0); },

    // ==========================================
    // FILE SYSTEM FUNCTIONS (WITH SECURITY)
    // ==========================================
    
    /**
     * fs.read(path_ptr, path_len) -> ptr to file contents
     * Requires: FS_READ capability
     */
    fs_read: (pathPtr) => {
      // SECURITY: Require capability
      securityContext.require(Capabilities.FS_READ);
      
      if (!memoryInstance) {
        throw new SecurityError("Memory not initialized");
      }
      
      if (pathPtr < 0 || pathPtr > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      
      // Read the path from memory
      const pathBytes = cStringBytes(pathPtr);
      const filePath = new TextDecoder("utf-8").decode(pathBytes);
      
      try {
        // Read the file
        const content = fs.readFileSync(filePath, "utf-8");

        // Hand the contents back as a NUL-terminated string. Returning 0 here
        // looked harmless but pointed at the module's own data segment, so
        // `print(fs.read("data.txt"))` printed the path back instead of the
        // file.
        return allocHostString(Buffer.from(content, "utf-8"));
      } catch (error) {
        throw new SecurityError(`File read error: ${error.message}`);
      }
    },
    
    /**
     * fs.write(path_ptr, path_len, data_ptr, data_len)
     * Requires: FS_WRITE capability
     */
    fs_write: (pathPtr, dataPtr) => {
      securityContext.require(Capabilities.FS_WRITE);
      
      if (!memoryInstance) {
        throw new SecurityError("Memory not initialized");
      }
      
      // Validate memory bounds
      if (pathPtr < 0 || pathPtr > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      if (pathPtr < 0 || pathPtr > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      
      const pathBytes = cStringBytes(pathPtr);
      const dataBytes = cStringBytes(dataPtr);
      const filePath = new TextDecoder("utf-8").decode(pathBytes);
      const fileData = Buffer.from(dataBytes);
      
      try {
        fs.writeFileSync(filePath, fileData);
        return 0;
      } catch (error) {
        throw new SecurityError(`File write error: ${error.message}`);
      }
    },
    
    /**
     * fs.delete(path_ptr, path_len)
     * Requires: FS_DELETE capability
     */
    fs_delete: (pathPtr) => {
      securityContext.require(Capabilities.FS_DELETE);
      
      if (!memoryInstance) {
        throw new SecurityError("Memory not initialized");
      }
      
      if (pathPtr < 0 || pathPtr > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      
      const pathBytes = cStringBytes(pathPtr);
      const filePath = new TextDecoder("utf-8").decode(pathBytes);
      
      try {
        fs.unlinkSync(filePath);
        return 0;
      } catch (error) {
        throw new SecurityError(`File delete error: ${error.message}`);
      }
    },

    // ==========================================
    // AI FUNCTIONS (MOCK IMPLEMENTATION)
    // ==========================================
    
    /**
     * ai.generate(prompt_ptr, prompt_len) -> i32
     * Answers from the configured provider, or from this process's constants
     * when none is configured. A live provider needs `net.http`.
     */
    ai_generate: (promptPtr) => {
      if (!memoryInstance) {
        throw new SecurityError("Memory not initialized");
      }
      
      if (promptPtr < 0 || promptPtr > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      
      try {
        const promptBytes = cStringBytes(promptPtr);
        const prompt = new TextDecoder("utf-8").decode(promptBytes);
        
        // Answers come from `ai_provider.js`, so this runtime and `run.js`
        // produce the same text for the same configuration. The provider is
        // given this runtime's capability check as its authorizer: reaching a
        // hosted model is outbound network access, so a module running without
        // `net.http` cannot cause a request to be made on its behalf, however
        // the provider is configured.
        const response = aiProvider.generate(prompt);
        const shown = response.toString("utf-8");
        console.log(`🤖 AI Generate: ${prompt} -> ${shown}`);

        // The registry declares this as returning a string, so the result has
        // to go back into memory as a NUL-terminated buffer. The previous code
        // wrote it to a fixed offset and returned 0, so `print(ai.generate(..))`
        // printed the module's own first string instead of the response.
        return allocHostString(response);
      } catch (error) {
        if (error instanceof SecurityError) throw error;
        throw new SecurityError(`AI generation error: ${error.message}`);
      }
    },
    
    /**
     * ai.embed(text_ptr, text_len) -> i32
     * Answers from the configured provider, or from this process's constants
     * when none is configured. A live provider needs `net.http`.
     */
    ai_embed: (textPtr) => {
      if (!memoryInstance) {
        throw new SecurityError("Memory not initialized");
      }
      
      if (textPtr < 0 || textPtr > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      
      try {
        const textBytes = cStringBytes(textPtr);
        const text = new TextDecoder("utf-8").decode(textBytes);
        
        // The same provider, and so the same `net.http` requirement.
        const embedding = aiProvider.embed(text);
        const shown = embedding.toString("utf-8");
        console.log(`🔢 AI Embed: ${text} -> ${shown}`);
        
        return allocHostString(embedding);
      } catch (error) {
        if (error instanceof SecurityError) throw error;
        throw new SecurityError(`AI embedding error: ${error.message}`);
      }
    },
    
    /**
     * ai.classify(text_ptr, text_len) -> i32
     * Answers from the configured provider, or from this process's constants
     * when none is configured. A live provider needs `net.http`.
     */
    ai_classify: (textPtr) => {
      if (!memoryInstance) {
        throw new SecurityError("Memory not initialized");
      }
      
      if (textPtr < 0 || textPtr > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      
      try {
        const textBytes = cStringBytes(textPtr);
        const text = new TextDecoder("utf-8").decode(textBytes);
        
        // A live classifier is asked for one of the configured labels, and an
        // answer outside that set is an error rather than a value passed on.
        const classification = aiProvider.classify(text);
        const shown = classification.toString("utf-8");
        console.log(`🏷️  AI Classify: ${text} -> ${shown}`);

        return allocHostString(classification);
      } catch (error) {
        if (error instanceof SecurityError) throw error;
        throw new SecurityError(`AI classification error: ${error.message}`);
      }
    },

    // ==========================================
    // MATH FUNCTIONS (ALWAYS SAFE)
    // ==========================================
    
    abs: (n) => Math.abs(n),
    pow: (base, exp) => Math.pow(base, exp) | 0,
    sqrt: (n) => Math.sqrt(n) | 0,
    min: (a, b) => Math.min(a, b),
    max: (a, b) => Math.max(a, b),
    rand: (max) => Math.floor(Math.random() * max),

    // ==========================================
    // TIME FUNCTIONS (ALWAYS SAFE)
    // ==========================================
    
    // Not a Unix timestamp: ToInt32 of the millisecond clock, so a signed
    // i32 holding its low 32 bits — negative once bit 31 is set, wrapping
    // every 2^32 ms (~49.7 days), and not monotonic across the wrap. Same
    // host function and same value as `runtime/run.js`; see the comment
    // there for the full description. "ALWAYS SAFE" in the header above
    // means it needs no capability, not that it is deterministic — `rand`
    // on the line above is also always available and also nondeterministic.
    time: () => Date.now() | 0,
    sleep: (ms) => {
      // Sync sleep not supported
      console.warn("sleep() not supported in sync WASM");
    },

    // ==========================================
    // CRYPTO FUNCTIONS (WITH SECURITY)
    // ==========================================
    
    hash: (ptr) => {
      // Crypto operations should probably require explicit capability
      // For now, allow hashing as it's read-only
      if (!memoryInstance) return 0;
      if (ptr < 0 || ptr > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      
      const bytes = cStringBytes(ptr);
      const data = Buffer.from(bytes);
      const hash = crypto.createHash("sha256").update(data).digest("hex");
      console.log(`[hash] ${hash}`);
      return allocHostString(Buffer.from(hash, "utf-8"));
    },

    keccak: (ptr) => {
      if (!memoryInstance) return 0;
      if (ptr < 0 || ptr > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      
      const bytes = cStringBytes(ptr);
      const data = Buffer.from(bytes);
      // Keccak would require an additional library; SHA-256 stands in, as it
      // does in `run.js`, so both runtimes report the same digest.
      const hash = crypto.createHash("sha256").update(data).digest("hex");
      console.log(`[keccak256] ${hash} (using SHA256 approximation)`);
      return allocHostString(Buffer.from(hash, "utf-8"));
    },

    sha256: (ptr) => {
      if (!memoryInstance) return 0;
      if (ptr < 0 || ptr > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      
      const bytes = cStringBytes(ptr);
      const data = Buffer.from(bytes);
      const hash = crypto.createHash("sha256").update(data).digest("hex");
      console.log(`[sha256] ${hash}`);
      return allocHostString(Buffer.from(hash, "utf-8"));
    },

    // ==========================================
    // WEB3 FUNCTIONS
    //
    // These were inline constants, and the header called them "(MOCKED)" while
    // `web3.verify` returned 1 for every input - so a program checking a
    // signature was told the signature was good without anything being checked.
    //
    // They now go through the same provider as the open runtime, so a value is
    // either from the configured node or from a constant that the banner has
    // already named. The capability check and the bounds check stay here: they
    // are this runtime's job, and routing through a provider is no reason to
    // stop checking whether a program is allowed to ask, or whether its pointer
    // is inside its own memory.
    // ==========================================

    /**
     * web3.wallet() -> i32
     * The configured node's account, or a local constant the banner names.
     */
    web3_wallet: () => {
      securityContext.require(Capabilities.WEB3);
      if (!memoryInstance) {
        throw new SecurityError("Memory not initialized");
      }
      return allocHostString(Buffer.from(web3Provider.wallet(), "utf-8"));
    },

    /**
     * web3.sign(msg_ptr, msg_len) -> i32
     *
     * Local mode returns SHA-256 of the message, which is not a signature; live
     * mode asks the node for `personal_sign`, which is. The banner says which.
     */
    web3_sign: (msgPtr) => {
      securityContext.require(Capabilities.WEB3);
      if (!memoryInstance) return 0;
      if (msgPtr < 0 || msgPtr > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      const message = new TextDecoder("utf-8").decode(
        cStringBytes(msgPtr)
      );
      return allocHostString(Buffer.from(web3Provider.sign(message), "utf-8"));
    },

    /**
     * web3.verify(msg_ptr, msg_len, sig_ptr, sig_len) -> i32
     *
     * Local in both modes, and it used to return 1 unconditionally - which told a
     * program its signature was valid when nothing had been verified. It now
     * compares a SHA-256 of the message against the signature, which answers a
     * narrower question honestly, and the banner names it as local.
     */
    web3_verify: (msgPtr, sigPtr) => {
      securityContext.require(Capabilities.WEB3);
      if (!memoryInstance) return 0;
      if (
        msgPtr < 0 || msgPtr > memoryInstance.buffer.byteLength ||
        sigPtr < 0 || sigPtr > memoryInstance.buffer.byteLength
      ) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      const message = decodeCString(msgPtr);
      const signature = decodeCString(sigPtr);
      return web3Provider.verify(message, signature);
    },

    /**
     * web3.keccak(data_ptr, data_len) -> i32
     * Real Keccak-256 in live mode, the SHA3-256 approximation locally.
     */
    web3_keccak: (ptr) => {
      securityContext.require(Capabilities.WEB3);
      if (!memoryInstance) return 0;
      if (ptr < 0 || ptr > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      const data = new TextDecoder("utf-8").decode(
        cStringBytes(ptr)
      );
      const result = web3Provider.keccak(data);
      if (result.approximate) {
        console.log("\u26a0\ufe0f  web3.keccak is using SHA3-256 as a local approximation, not Keccak-256.");
        console.log("   A hash from this will not match a chain. Set ASTRIXA_WEB3_RPC_URL for real Keccak-256.");
      }
      return allocHostString(Buffer.from(result.hex, "utf-8"));
    },

    /**
     * web3.balance(addr_ptr) -> i32
     *
     * Truncated to 32 bits because that is what this builtin returns, and the
     * provider says so when it happens rather than letting a program compare a
     * truncated balance against a limit.
     */
    web3_balance: (ptr) => {
      securityContext.require(Capabilities.WEB3);
      if (!memoryInstance) return 0;
      if (ptr < 0 || ptr >= memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      return web3Provider.balance(decodeCString(ptr));
    },

    /**
     * web3.send(tx_ptr, tx_len) -> i32
     * A real broadcast in live mode. Locally, a hash derived from the
     * transaction so it is at least traceable to what was asked for.
     */
    web3_send: (txPtr) => {
      securityContext.require(Capabilities.WEB3);
      if (!memoryInstance) return 0;
      if (txPtr < 0 || txPtr > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      const txData = new TextDecoder("utf-8").decode(
        cStringBytes(txPtr)
      );
      return allocHostString(Buffer.from(web3Provider.send(txData), "utf-8"));
    },
  }
};

// ============================================================
// WASM LOADING AND EXECUTION
// ============================================================

/**
 * Load and run a WASM binary with security context
 */
function formatAbiValidationError(error) {
  if (error && (error.name === 'AbiValidationError' || error instanceof AbiValidationError)) {
    return `ABI validation failed [${error.code}]: ${error.message}`;
  }
  return error && error.message ? error.message : String(error);
}

async function runWasm(wasmPath, capabilities = DEFAULT_CAPABILITIES) {
  try {
    // Read WASM file
    const wasmBuffer = fs.readFileSync(wasmPath);

    // ABI/structural validation before instantiation (fail closed).
    validateWasmBytes(new Uint8Array(wasmBuffer), { runtimeKind: 'secure' });

    // Initialize security context
    securityContext = new SecurityContext(capabilities);
    aiProvider = buildAiProvider();
    web3Provider = buildWeb3Provider();
    
    console.log("🔒 ASTRIXA Runtime - Security Model: Default-Deny");
    console.log(`   Capabilities: ${Array.from(securityContext.capabilities).join(", ")}\n`);
    // Name the source of AI answers, so a transcript records whether a verdict
    // came from a model or from a constant in this runtime.
    console.log(`   AI provider: ${aiProvider.describe()}\n`);
    // Chain answers were constants until recently, and `web3.verify` returned 1
    // for every input. A transcript that cannot be read afterwards to tell a
    // node's answer from a constant is not evidence of anything, so the source is
    // named before the program runs.
    console.log(`   Web3 provider: ${web3Provider.describe()}`);
    console.log(`   local regardless of mode: ${WEB3_LOCAL_ONLY.join(", ")}`);
    if (web3Provider.mode === "live") {
      console.log(`   ${web3TruncationNotice()}`);
    }
    console.log("");
    
    // Instantiate WASM module with stdlib imports
    const wasmModule = await WebAssembly.instantiate(wasmBuffer, astrixaStdlib);
    const exports = wasmModule.instance.exports;
    
    // Set memory instance
    if (exports.memory) {
      memoryInstance = exports.memory;
    }

    // The module's own allocator, if it exports one (every module compiled
    // since the shared-heap fix does). Host strings are allocated through it,
    // so they land in the same bump sequence as arrays and records rather than
    // in a second region the module heap can grow into. This is the module's
    // own linear memory either way - calling the export grants no capability
    // this runtime gates.
    moduleAlloc =
      typeof exports.__alloc === "function" ? exports.__alloc : null;

    console.log("🚀 ASTRIXA Runtime - Executing WASM\n");

    // Call main function
    if (exports.main) {
      try {
        const result = exports.main();
        console.log(`\n✅ Program completed (exit code: ${result})`);
        return result;
      } catch (error) {
        if (error instanceof SecurityError) {
          console.error(`\n❌ ${error.name}: ${error.message}`);
          process.exit(1);
        }
        throw error;
      }
    } else {
      console.error("❌ Error: No 'main' function found");
      process.exit(1);
    }
  } catch (error) {
    if (error instanceof SecurityError) {
      console.error(`❌ ${error.name}: ${error.message}`);
    } else if (error instanceof AbiValidationError) {
      console.error(`❌ Runtime Error: ${formatAbiValidationError(error)}`);
    } else {
      console.error("❌ Runtime Error:", error.message);
    }
    process.exit(1);
  }
}

/**
 * Load WAT and convert to WASM
 */
async function runWat(watPath, capabilities = DEFAULT_CAPABILITIES) {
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
    validateWasmBytes(new Uint8Array(bytes), { runtimeKind: 'secure' });
    const wasmPath = watPath.replace(/\.wat$/, ".wasm");
    fs.writeFileSync(wasmPath, Buffer.from(bytes));
    await runWasm(wasmPath, capabilities);
  } catch (error) {
    console.error("❌ Error converting WAT to WASM:", formatAbiValidationError(error));
    console.error("\n💡 Tip: Make sure WAT is valid and ABI is supported");
    process.exit(1);
  }
}

// ============================================================
// MAIN ENTRY POINT
// ============================================================

async function main() {
  const args = process.argv.slice(2);

  if (args.length === 0) {
    console.log("ASTRIXA WASM Runtime - Secure Execution Environment");
    console.log("\nUsage:");
    console.log("  node run.js <file.wasm>    Run compiled WASM");
    console.log("  node run.js <file.wat>     Run WAT (converts first)");
    console.log("\nEnvironment Variables:");
    console.log("  ASTRIXA_CAPABILITIES      Comma-separated list of allowed capabilities");
    console.log("  ASTRIXA_ALLOW_FS_READ     Enable file read access");
    console.log("  ASTRIXA_ALLOW_FS_WRITE    Enable file write access");
    console.log("  ASTRIXA_ALLOW_PROCESS_EXIT Enable process.exit()");
    console.log("  ASTRIXA_ALLOW_WEB3        Enable web3 mocked ops (wallet/sign/send)");
    console.log("  ASTRIXA_ALLOW_NETWORK     Allow outbound HTTP (required by a live AI provider)");
    console.log("\nExample:");
    console.log("  node run.js program.wasm");
    console.log("  ASTRIXA_ALLOW_FS_READ=1 node run.js program.wasm");
    process.exit(0);
  }

  // Parse capabilities from environment
  let capabilities = new Set(DEFAULT_CAPABILITIES);
  
  if (process.env.ASTRIXA_ALLOW_FS_READ) {
    capabilities.add(Capabilities.FS_READ);
  }
  if (process.env.ASTRIXA_ALLOW_FS_WRITE) {
    capabilities.add(Capabilities.FS_WRITE);
  }
  if (process.env.ASTRIXA_ALLOW_FS_DELETE) {
    capabilities.add(Capabilities.FS_DELETE);
  }
  if (process.env.ASTRIXA_ALLOW_PROCESS_EXIT) {
    capabilities.add(Capabilities.PROCESS_EXIT);
  }
  if (process.env.ASTRIXA_ALLOW_WEB3) {
    capabilities.add(Capabilities.WEB3);
  }
  if (process.env.ASTRIXA_ALLOW_NETWORK) {
    capabilities.add(Capabilities.NET_HTTP);
  }
  if (process.env.ASTRIXA_CAPABILITIES) {
    const caps = process.env.ASTRIXA_CAPABILITIES.split(",");
    caps.forEach(cap => capabilities.add(cap.trim()));
  }

  const filePath = args[0];

  if (!fs.existsSync(filePath)) {
    console.error(`❌ Error: File not found: ${filePath}`);
    process.exit(1);
  }

  const ext = path.extname(filePath);

  if (ext === ".wasm") {
    await runWasm(filePath, capabilities);
  } else if (ext === ".wat") {
    await runWat(filePath, capabilities);
  } else {
    console.error(`❌ Error: Unsupported file type: ${ext}`);
    process.exit(1);
  }
}

if (require.main === module) {
  main().catch((error) => {
    console.error("❌ Fatal error:", error);
    process.exit(1);
  });
}

// Minimal testability seam (M1-C Phase 3/4): exposes actual runtime env without
// changing CLI behavior. Setters are test-only; not used by runtime execution.
function __setSecurityContext(ctx) { securityContext = ctx; }
function __setMemoryInstance(mem) { memoryInstance = mem; moduleAlloc = null; hostAllocCursor = 0; }
function __setAiProvider(p) { aiProvider = p; }
function __setWeb3Provider(p) { web3Provider = p; }
module.exports = {
  astrixaStdlib,
  SecurityContext,
  Capabilities,
  DEFAULT_CAPABILITIES,
  SecurityError,
  buildAiProvider,
  buildWeb3Provider,
  __setSecurityContext,
  __setMemoryInstance,
  __setAiProvider,
  __setWeb3Provider,
};
