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
 * Hand out a NUL-terminated region of the module's memory for the host to
 * return a string in, and return its address.
 *
 * The compiler's allocator owns the low addresses, so this starts at the end of
 * the first page and grows the memory as needed. A cursor rather than a fixed
 * offset per call site: the earlier approach gave every builtin a hardcoded
 * address, so a second call to the same builtin overwrote the first result.
 */
let hostAllocCursor = 65536;

function allocHostString(bytes) {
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

// ============================================================
// STDLIB FUNCTIONS WITH SECURITY
// ============================================================

const astrixaStdlib = {
  env: {
    // ==========================================
    // CORE I/O FUNCTIONS
    // ==========================================
    
    print_str: (ptr, len) => {
      // Check capability
      securityContext.require(Capabilities.IO_PRINT);
      
      if (!memoryInstance) {
        throw new SecurityError("Memory not initialized");
      }
      
      if (ptr < 0 || len < 0 || ptr + len > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      
      const bytes = new Uint8Array(memoryInstance.buffer, ptr, len);
      const text = new TextDecoder("utf-8").decode(bytes);
      process.stdout.write(text);
    },

    println_str: (ptr, len) => {
      securityContext.require(Capabilities.IO_PRINT);
      
      if (!memoryInstance) {
        throw new SecurityError("Memory not initialized");
      }
      
      if (ptr < 0 || len < 0 || ptr + len > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      
      const bytes = new Uint8Array(memoryInstance.buffer, ptr, len);
      const text = new TextDecoder("utf-8").decode(bytes);
      console.log(text);
    },

    // Integers reach the host as a single value rather than a (ptr, len) pair,
    // because lowering picks the import from the argument's type. Without these
    // the secure runtime cannot instantiate a module that prints an integer.
    print_int: (value) => {
      securityContext.require(Capabilities.IO_PRINT);
      process.stdout.write(String(value | 0));
    },

    println_int: (value) => {
      securityContext.require(Capabilities.IO_PRINT);
      process.stdout.write(String(value | 0) + "\n");
    },

    // A string the host itself produced (ai.generate, fs.read, web3.wallet, ...)
    // arrives as one pointer to a NUL-terminated buffer. The bound is checked
    // before each byte is read, because indexing past the end of a
    // WebAssembly.Memory yields `undefined` rather than throwing.
    print_cstr: (ptr) => {
      securityContext.require(Capabilities.IO_PRINT);

      if (!memoryInstance) {
        throw new SecurityError("Memory not initialized");
      }

      process.stdout.write(decodeCString(ptr));
    },

    println_cstr: (ptr) => {
      securityContext.require(Capabilities.IO_PRINT);

      if (!memoryInstance) {
        throw new SecurityError("Memory not initialized");
      }

      console.log(decodeCString(ptr));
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
     * string_eq(a_ptr, a_len, b_ptr, b_len) -> i32
     * Compare two (ptr, len) pairs of text. Returns 1 if equal, 0 otherwise.
     */
    string_eq: (aPtr, aLen, bPtr, bLen) => {
      if (aLen !== bLen) return 0;
      if (!memoryInstance) return 1;
      // Both ranges are checked before any byte is read, so a comparison cannot
      // be used to probe memory outside what the module was given.
      if (
        aPtr < 0 || aLen < 0 || aPtr + aLen > memoryInstance.buffer.byteLength ||
        bPtr < 0 || bLen < 0 || bPtr + bLen > memoryInstance.buffer.byteLength
      ) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      const bytes = new Uint8Array(memoryInstance.buffer);
      for (let i = 0; i < aLen; i++) {
        if (bytes[aPtr + i] !== bytes[bPtr + i]) return 0;
      }
      return 1;
    },

    exit: (code) => {
      securityContext.require(Capabilities.PROCESS_EXIT);
      console.log(`\n🔚 Program exited with code: ${code}`);
      process.exit(code);
    },

    panic: (ptr, len) => {
      if (!memoryInstance) {
        throw new SecurityError("Memory not initialized");
      }
      
      if (ptr < 0 || len < 0 || ptr + len > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      
      const bytes = new Uint8Array(memoryInstance.buffer, ptr, len);
      const message = new TextDecoder("utf-8").decode(bytes);
      console.error(`\n❌ ASTRIXA PANIC: ${message}`);
      process.exit(1);
    },

    // ==========================================
    // FILE SYSTEM FUNCTIONS (WITH SECURITY)
    // ==========================================
    
    /**
     * fs.read(path_ptr, path_len) -> ptr to file contents
     * Requires: FS_READ capability
     */
    fs_read: (pathPtr, pathLen) => {
      // SECURITY: Require capability
      securityContext.require(Capabilities.FS_READ);
      
      if (!memoryInstance) {
        throw new SecurityError("Memory not initialized");
      }
      
      if (pathPtr < 0 || pathLen < 0 || pathPtr + pathLen > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      
      // Read the path from memory
      const pathBytes = new Uint8Array(memoryInstance.buffer, pathPtr, pathLen);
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
    fs_write: (pathPtr, pathLen, dataPtr, dataLen) => {
      securityContext.require(Capabilities.FS_WRITE);
      
      if (!memoryInstance) {
        throw new SecurityError("Memory not initialized");
      }
      
      // Validate memory bounds
      if (pathPtr < 0 || pathLen < 0 || pathPtr + pathLen > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      if (dataPtr < 0 || dataLen < 0 || dataPtr + dataLen > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      
      const pathBytes = new Uint8Array(memoryInstance.buffer, pathPtr, pathLen);
      const dataBytes = new Uint8Array(memoryInstance.buffer, dataPtr, dataLen);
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
    fs_delete: (pathPtr, pathLen) => {
      securityContext.require(Capabilities.FS_DELETE);
      
      if (!memoryInstance) {
        throw new SecurityError("Memory not initialized");
      }
      
      if (pathPtr < 0 || pathLen < 0 || pathPtr + pathLen > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      
      const pathBytes = new Uint8Array(memoryInstance.buffer, pathPtr, pathLen);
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
    ai_generate: (promptPtr, promptLen) => {
      if (!memoryInstance) {
        throw new SecurityError("Memory not initialized");
      }
      
      if (promptPtr < 0 || promptLen < 0 || promptPtr + promptLen > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      
      try {
        const promptBytes = new Uint8Array(memoryInstance.buffer, promptPtr, promptLen);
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
    ai_embed: (textPtr, textLen) => {
      if (!memoryInstance) {
        throw new SecurityError("Memory not initialized");
      }
      
      if (textPtr < 0 || textLen < 0 || textPtr + textLen > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      
      try {
        const textBytes = new Uint8Array(memoryInstance.buffer, textPtr, textLen);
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
    ai_classify: (textPtr, textLen) => {
      if (!memoryInstance) {
        throw new SecurityError("Memory not initialized");
      }
      
      if (textPtr < 0 || textLen < 0 || textPtr + textLen > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      
      try {
        const textBytes = new Uint8Array(memoryInstance.buffer, textPtr, textLen);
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
    
    time: () => Date.now() | 0,
    sleep: (ms) => {
      // Sync sleep not supported
      console.warn("sleep() not supported in sync WASM");
    },

    // ==========================================
    // CRYPTO FUNCTIONS (WITH SECURITY)
    // ==========================================
    
    hash: (ptr, len) => {
      // Crypto operations should probably require explicit capability
      // For now, allow hashing as it's read-only
      if (!memoryInstance) return 0;
      if (ptr < 0 || len < 0 || ptr + len > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      
      const bytes = new Uint8Array(memoryInstance.buffer, ptr, len);
      const data = Buffer.from(bytes);
      const hash = crypto.createHash("sha256").update(data).digest("hex");
      console.log(`[hash] ${hash}`);
      return allocHostString(Buffer.from(hash, "utf-8"));
    },

    keccak: (ptr, len) => {
      if (!memoryInstance) return 0;
      if (ptr < 0 || len < 0 || ptr + len > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      
      const bytes = new Uint8Array(memoryInstance.buffer, ptr, len);
      const data = Buffer.from(bytes);
      // Keccak would require an additional library; SHA-256 stands in, as it
      // does in `run.js`, so both runtimes report the same digest.
      const hash = crypto.createHash("sha256").update(data).digest("hex");
      console.log(`[keccak256] ${hash} (using SHA256 approximation)`);
      return allocHostString(Buffer.from(hash, "utf-8"));
    },

    sha256: (ptr, len) => {
      if (!memoryInstance) return 0;
      if (ptr < 0 || len < 0 || ptr + len > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      
      const bytes = new Uint8Array(memoryInstance.buffer, ptr, len);
      const data = Buffer.from(bytes);
      const hash = crypto.createHash("sha256").update(data).digest("hex");
      console.log(`[sha256] ${hash}`);
      return allocHostString(Buffer.from(hash, "utf-8"));
    },

    // ==========================================
    // WEB3 FUNCTIONS (MOCKED)
    // ==========================================

    /**
     * web3.wallet() -> i32
     * Returns a mock wallet address as a string. No keys are stored here.
     */
    web3_wallet: () => {
      securityContext.require(Capabilities.WEB3);
      if (!memoryInstance) {
        throw new SecurityError("Memory not initialized");
      }
      // Mock wallet address (in production, connect to MetaMask/WalletConnect)
      const walletAddress = "0x742d35Cc6634C0532925a3b844Bc9e7595f0bEb5";
      console.log(`💼 Web3 Wallet: ${walletAddress}`);
      return allocHostString(Buffer.from(walletAddress, "utf-8"));
    },

    /**
     * web3.sign(msg_ptr, msg_len) -> i32
     * Mock signing: returns a deterministic signature as a string.
     */
    web3_sign: (msgPtr, msgLen) => {
      securityContext.require(Capabilities.WEB3);
      if (!memoryInstance) return 0;
      if (msgPtr < 0 || msgLen < 0 || msgPtr + msgLen > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      const bytes = new Uint8Array(memoryInstance.buffer, msgPtr, msgLen);
      const message = new TextDecoder("utf-8").decode(bytes);
      const signature = crypto.createHash("sha256").update(message).digest("hex");
      console.log(`✍️  Web3 Sign: "${message}" -> 0x${signature.substring(0, 16)}...`);
      return allocHostString(Buffer.from("0x" + signature, "utf-8"));
    },

    /**
     * web3.verify(msg_ptr, msg_len, sig_ptr, sig_len) -> i32
     * Mock verify: always returns 1 (true) when capability granted.
     */
    web3_verify: (msgPtr, msgLen, sigPtr, sigLen) => {
      securityContext.require(Capabilities.WEB3);
      if (!memoryInstance) return 1;
      if (
        msgPtr < 0 || msgLen < 0 || msgPtr + msgLen > memoryInstance.buffer.byteLength ||
        sigPtr < 0 || sigLen < 0 || sigPtr + sigLen > memoryInstance.buffer.byteLength
      ) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      const msgBytes = new Uint8Array(memoryInstance.buffer, msgPtr, msgLen);
      const message = new TextDecoder("utf-8").decode(msgBytes);
      const sigBytes = new Uint8Array(memoryInstance.buffer, sigPtr, sigLen);
      const signature = new TextDecoder("utf-8").decode(sigBytes);
      console.log(`✅ Web3 Verify: "${message}" with ${signature.substring(0, 16)}...`);
      return 1;
    },

    /**
     * web3.keccak(data_ptr, data_len) -> i32
     * Mock keccak: returns the digest as a hex string.
     */
    web3_keccak: (ptr, len) => {
      securityContext.require(Capabilities.WEB3);
      if (!memoryInstance) return 0;
      if (ptr < 0 || len < 0 || ptr + len > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      const bytes = new Uint8Array(memoryInstance.buffer, ptr, len);
      const data = new TextDecoder("utf-8").decode(bytes);
      const hash = crypto.createHash("sha3-256").update(data).digest("hex");
      console.log(`🔐 Web3 Keccak: "${data}" -> 0x${hash.substring(0, 16)}...`);
      return allocHostString(Buffer.from("0x" + hash, "utf-8"));
    },

    /**
     * web3.balance(addr_ptr) -> i32
     * Mock balance: 1 ETH in wei, truncated to 32 bits.
     */
    web3_balance: (ptr) => {
      securityContext.require(Capabilities.WEB3);
      if (!memoryInstance) return 0;
      if (ptr < 0 || ptr >= memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      const balance = 1000000000000000000; // 1 ETH in wei
      console.log(`💰 Web3 Balance: ${balance} wei (1 ETH)`);
      return balance | 0;
    },

    /**
     * web3.send(tx_ptr, tx_len) -> i32
     * Mock send: returns a transaction hash as a string.
     */
    web3_send: (txPtr, txLen) => {
      securityContext.require(Capabilities.WEB3);
      if (!memoryInstance) return 0;
      if (txPtr < 0 || txLen < 0 || txPtr + txLen > memoryInstance.buffer.byteLength) {
        throw new SecurityError("Memory access out of bounds", "MEM_BOUNDS");
      }
      const bytes = new Uint8Array(memoryInstance.buffer, txPtr, txLen);
      const txData = new TextDecoder("utf-8").decode(bytes);
      const txHash = crypto.randomBytes(32).toString("hex");
      console.log(`📤 Web3 Send: ${txData} -> 0x${txHash.substring(0, 16)}...`);
      return allocHostString(Buffer.from("0x" + txHash, "utf-8"));
    },
  }
};

// ============================================================
// WASM LOADING AND EXECUTION
// ============================================================

/**
 * Load and run a WASM binary with security context
 */
async function runWasm(wasmPath, capabilities = DEFAULT_CAPABILITIES) {
  try {
    // Initialize security context
    securityContext = new SecurityContext(capabilities);
    aiProvider = buildAiProvider();
    
    console.log("🔒 ASTRIXA Runtime - Security Model: Default-Deny");
    console.log(`   Capabilities: ${Array.from(securityContext.capabilities).join(", ")}\n`);
    // Name the source of AI answers, so a transcript records whether a verdict
    // came from a model or from a constant in this runtime.
    console.log(`   AI provider: ${aiProvider.describe()}\n`);
    
    // Read WASM file
    const wasmBuffer = fs.readFileSync(wasmPath);
    
    // Instantiate WASM module with stdlib imports
    const wasmModule = await WebAssembly.instantiate(wasmBuffer, astrixaStdlib);
    const exports = wasmModule.instance.exports;
    
    // Set memory instance
    if (exports.memory) {
      memoryInstance = exports.memory;
    }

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
    const { execSync } = require("child_process");
    const wasmPath = watPath.replace(/\.wat$/, ".wasm");
    
    console.log("🔧 Converting WAT to WASM...");
    execSync(`wat2wasm ${watPath} -o ${wasmPath}`, { stdio: "inherit" });
    
    await runWasm(wasmPath, capabilities);
  } catch (error) {
    console.error("❌ Error converting WAT to WASM:", error.message);
    console.error("\n💡 Tip: Install WABT toolkit: npm install -g wabt");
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

main().catch((error) => {
  console.error("❌ Fatal error:", error);
  process.exit(1);
});
