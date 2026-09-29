/**
 * ASTRIXA Web3 provider
 *
 * The `web3.*` builtins returned hardcoded values: a fixed address, a SHA-256
 * standing in for a signature, one ETH, a random transaction hash. A program
 * printed those and the output looked like it had consulted a chain. This module
 * separates the two cases that were being conflated, in the same shape as
 * `ai_provider.js`:
 *
 *   - **live**  - a JSON-RPC endpoint is configured, and the answer came from a
 *                 node.
 *   - **local** - no endpoint is configured, and the answer came from here.
 *
 * The single rule that matters: **a configured provider never falls back to the
 * local answers.** If an endpoint is set and the call fails, the program fails.
 * A silent fallback would let a workflow approve a transaction against a
 * fabricated balance, and the transcript would be indistinguishable from one that
 * reached a chain.
 *
 * ## Configuration
 *
 * | Variable                   | Meaning                                    | Default                    |
 * | -------------------------- | ------------------------------------------ | -------------------------- |
 * | `ASTRIXA_WEB3_RPC_URL`     | Set to any non-empty value to go live      | unset (local)              |
 * | `ASTRIXA_WEB3_ADDRESS`     | Address for `wallet` and a `balance` default | `eth_accounts[0]`          |
 * | `ASTRIXA_WEB3_TIMEOUT_MS`  | Per-request timeout                        | `15000`                    |
 * | `ASTRIXA_WEB3_MOCK_WALLET` | Local address                              | a fixed `0x…` address      |
 * | `ASTRIXA_WEB3_MOCK_BALANCE`| Local balance, in wei                      | `1000000000000000000`      |
 * | `ASTRIXA_WEB3_MOCK_SIGN`   | Local signature, replacing SHA-256 of the message | SHA-256 of the message |
 * | `ASTRIXA_WEB3_MOCK_SEND`   | Local transaction hash template, `{tx}` filled | derived from the transaction |
 *
 * The `ASTRIXA_WEB3_MOCK_*` knobs are what make the paths reachable without a
 * node: point a program at a different local balance and the same source changes
 * its decision.
 *
 * ## What cannot be live, and why
 *
 * `web3.verify` is **always local**, in either mode, and the runtime says so in
 * its banner. Verifying a signature means recovering a public key from a
 * signature over a message - secp256k1 `ecrecover` - and a JSON-RPC node exposes
 * no method for it. The local answer is a SHA-256 comparison: it tells you two
 * strings match, not that one signed the other. Reporting it as a verification
 * would be the exact conflation this module exists to remove, so it is labelled
 * rather than dressed up.
 *
 * `web3.balance` truncates. An Ethereum balance is a 256-bit quantity of wei and
 * the builtin returns one `i32`, so a real balance does not fit. The truncation
 * is announced on the wire - see `truncationNotice` - because a balance that
 * silently loses its high bits looks like a small balance, and a program
 * comparing it against a limit would be reasoning about a number that is not the
 * account's.
 *
 * ## Why a subprocess
 *
 * WebAssembly imports have to be synchronous, and this runtime is synchronous
 * inside the WASM call. Node has no synchronous HTTP client in its standard
 * library and `Atomics.wait` is rejected on the main thread, so the request is
 * made by `curl` and waited on: a process per call, which is why a live endpoint
 * is opt-in behind an environment variable rather than something every program
 * pays for. The same reasoning, and the same cost, as `ai_provider.js`.
 */

const { execFileSync } = require("child_process");
const crypto = require("crypto");

const DEFAULTS = {
  timeoutMs: 15000,
  // Used only when the node has no unlocked account to report.
  mockWallet: "0x742d35Cc6634C0532925a3b844Bc9e7595f0bEb5",
  mockBalance: "1000000000000000000",
};

/** Functions that cannot reach a node, whatever the mode. */
const LOCAL_ONLY = ["web3.verify"];

/** Read an environment string, treating blank as unset. */
function envString(env, name, fallback) {
  const raw = env[name];
  if (typeof raw !== "string" || raw.trim() === "") return fallback;
  return raw.trim();
}

/** Read a positive integer from the environment. */
function envInt(env, name, fallback) {
  const raw = env[name];
  if (raw === undefined || String(raw).trim() === "") return fallback;
  const parsed = Number.parseInt(String(raw).trim(), 10);
  if (!Number.isFinite(parsed) || parsed <= 0) {
    throw new Error(`${name} must be a positive integer, got: ${raw}`);
  }
  return parsed;
}

/** Shorten a string for a message, so an error stays readable. */
function truncate(text, limit = 200) {
  const flat = String(text);
  if (flat.length <= limit) return flat;
  return `${flat.slice(0, limit)}...`;
}

/** Error carrying the provider detail, so a bad endpoint is diagnosable. */
class Web3ProviderError extends Error {
  constructor(message) {
    super(message);
    this.name = "Web3ProviderError";
  }
}

/** Post a JSON-RPC request and return the `result`. */
function rpcCall(url, method, params, { timeoutMs }) {
  // `-w \n%{http_code}` appends the status after the body so the two can be
  // split without parsing the body first. A response body can contain anything,
  // including newlines, so the split has to come from the end.
  const payload = { jsonrpc: "2.0", id: 1, method, params };

  const args = [
    "--silent",
    "--show-error",
    "--request", "POST",
    "--max-time", String(Math.ceil(timeoutMs / 1000)),
    "--header", "Content-Type: application/json",
    "--write-out", "\n%{http_code}",
    "--data-binary", JSON.stringify(payload),
    url,
  ];

  let raw;
  try {
    raw = execFileSync("curl", args, {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
      maxBuffer: 32 * 1024 * 1024,
    });
  } catch (error) {
    // curl's stderr explains transport problems (DNS, refused connection, TLS).
    const detail = (error.stderr || "").toString().trim();
    throw new Web3ProviderError(
      `request to ${url} failed: ${truncate(detail || error.message)}`
    );
  }

  const split = raw.lastIndexOf("\n");
  if (split === -1) {
    throw new Web3ProviderError(`no HTTP status in the response from ${url}`);
  }
  const body = raw.slice(0, split);
  const status = Number.parseInt(raw.slice(split + 1).trim(), 10);

  if (!Number.isFinite(status)) {
    throw new Web3ProviderError(`unreadable HTTP status from ${url}`);
  }
  if (status < 200 || status >= 300) {
    throw new Web3ProviderError(`${method} returned HTTP ${status}: ${truncate(body)}`);
  }

  let parsed;
  try {
    parsed = JSON.parse(body);
  } catch {
    throw new Web3ProviderError(`${method} returned a body that is not JSON: ${truncate(body)}`);
  }

  // A JSON-RPC error is reported as one. Falling back to the local answer here
  // would be the failure this module exists to prevent.
  if (parsed && parsed.error) {
    const message = parsed.error.message || JSON.stringify(parsed.error);
    throw new Web3ProviderError(`${method} failed: ${truncate(message)}`);
  }

  return parsed ? parsed.result : undefined;
}

/**
 * Whether a 256-bit hex quantity survives being held in a signed 32-bit integer.
 *
 * Exported because a caller that truncates without saying so is producing a
 * number that looks like a balance and is not.
 */
function fitsInI32(quantity) {
  const asBig = BigInt(quantity);
  return asBig >= -2147483648n && asBig <= 2147483647n;
}

/** The largest magnitude a signed 32-bit integer can hold, as a 256-bit hex. */
const I32_MAX_HEX = "0x7fffffff";

/** Truncate a 256-bit hex quantity to 32 bits, announcing it. */
function truncateToI32(quantity, what) {
  const asBig = BigInt(quantity);
  if (fitsInI32(quantity)) return Number(asBig);

  // Keep the low 32 bits, which is what a truncating cast would do, and say so.
  const low = BigInt.asUintN(32, asBig);
  const signed = BigInt.asIntN(32, low);
  console.log(
    `⚠️  ${what} is ${quantity} (${asBig.toString()} wei), which does not fit in the ` +
      `32-bit integer this builtin returns. Reporting the low 32 bits as ${signed.toString()}. ` +
      `A comparison against this value is not a comparison against the account's balance.`
  );
  return Number(signed);
}

/** An announcement a caller should print once, if truncation happened. */
function truncationNotice() {
  return (
    "balances are 256-bit and this builtin returns one 32-bit integer, so a live " +
    "balance is truncated. The runtime says so when it happens."
  );
}

/**
 * The local provider: constants from this process, no network.
 *
 * Deliberately shaped to look like the live one, so a program cannot tell by the
 * shape of the answer - only by the banner, which says which mode ran.
 */
function createLocalProvider(env, config) {
  const mockWallet = envString(env, "ASTRIXA_WEB3_MOCK_WALLET", DEFAULTS.mockWallet);
  const mockBalance = envString(env, "ASTRIXA_WEB3_MOCK_BALANCE", DEFAULTS.mockBalance);
  // An override replaces the signature wholesale rather than being a template.
  // That keeps `sign` and `verify` coherent by default - the pair has to agree,
  // or a local program that signs and then verifies would fail for a reason that
  // has nothing to do with the program - and it makes the override a useful
  // counterfactual: any value other than SHA-256 of the message is rejected.
  const mockSign = envString(env, "ASTRIXA_WEB3_MOCK_SIGN", "");
  const mockSendTemplate = envString(env, "ASTRIXA_WEB3_MOCK_SEND", "local-{tx}");

  return {
    mode: "local",
    config,
    needsNetwork: false,

    wallet() {
      return config.address || mockWallet;
    },

    sign(message) {
      if (mockSign !== "") return mockSign;
      return crypto.createHash("sha256").update(message).digest("hex");
    },

    // Not a signature check. See the note at the top of this file.
    verify(message, signature) {
      const expected = crypto.createHash("sha256").update(message).digest("hex");
      return expected === signature ? 1 : 0;
    },

    // A local Keccak cannot be Keccak: the padding Keccak-256 uses differs from
    // SHA3-256, and Node's `sha3-256` is the latter. Saying so is better than
    // returning a hash that does not match what a chain would compute.
    keccak(data) {
      return {
        hex: "0x" + crypto.createHash("sha3-256").update(data).digest("hex"),
        approximate: true,
      };
    },

    balance(address) {
      void address;
      return truncateToI32(mockBalance, "the local balance");
    },

    send(tx) {
      return mockSendTemplate.split("{tx}").join(tx);
    },

    describe() {
      return "local (no ASTRIXA_WEB3_RPC_URL set; addresses, balances and hashes are constants from this process)";
    },
  };
}

/** The live provider: a JSON-RPC endpoint, and nothing else. */
function createLiveProvider(env, config, authorize) {
  const url = config.rpcUrl;

  const call = (method, params = []) => {
    if (authorize) authorize("net.http");
    return rpcCall(url, method, params, { timeoutMs: config.timeoutMs });
  };

  // Whatever this resolves to is printed once, so a transcript can be read
  // afterwards to tell a chain's answer from a local one.
  const address = config.address;

  return {
    mode: "live",
    config,
    needsNetwork: true,

    wallet() {
      if (address) return address;
      const accounts = call("eth_accounts");
      if (!Array.isArray(accounts) || accounts.length === 0) {
        throw new Web3ProviderError(
          "eth_accounts returned no addresses. Unlock an account on the node, or set " +
            "ASTRIXA_WEB3_ADDRESS."
        );
      }
      return accounts[0];
    },

    sign(message) {
      // `personal_sign` is what a node with an unlocked account exposes. A node
      // without one answers with an error, which propagates: a program that asked
      // for a signature must not be handed a local hash instead.
      const from = this.wallet();
      const signature = call("personal_sign", [hexUtf8(message), from]);
      if (typeof signature !== "string" || signature === "") {
        throw new Web3ProviderError("personal_sign returned no signature");
      }
      return signature;
    },

    verify() {
      // Unreachable: `createProvider` routes this to the local implementation and
      // the banner says so. Present so that reaching for it is a visible mistake
      // rather than an accidental live answer.
      throw new Web3ProviderError(
        "web3.verify cannot be answered by a node; see the banner and runtime/web3_provider.js"
      );
    },

    keccak(data) {
      // `web3_sha3` is the standard method and it is real Keccak-256, unlike the
      // local SHA3-256 approximation.
      return { hex: call("web3_sha3", [hexUtf8(data)]), approximate: false };
    },

    balance(who) {
      const target = who || this.wallet();
      const quantity = call("eth_getBalance", [target, "latest"]);
      return truncateToI32(quantity, `the balance of ${target}`);
    },

    send(tx) {
      const hash = call("eth_sendTransaction", [{ from: this.wallet(), data: hexUtf8(tx) }]);
      if (typeof hash !== "string" || hash === "") {
        throw new Web3ProviderError("eth_sendTransaction returned no hash");
      }
      return hash;
    },

    describe() {
      return `live (${url})`;
    },
  };
}

/** Encode text as a 0x-prefixed hex string, the form a node expects. */
function hexUtf8(text) {
  return "0x" + Buffer.from(String(text), "utf-8").toString("hex");
}

/**
 * The provider, in whichever mode the environment asks for.
 *
 * `verify` is bound to the local implementation in both modes. It cannot be
 * answered by a node, and a live-looking answer to it would be the one
 * fabricated result this module exists to prevent.
 */
function createProvider(env = process.env, authorize = null) {
  const rpcUrl = envString(env, "ASTRIXA_WEB3_RPC_URL", "");
  const config = {
    rpcUrl,
    address: envString(env, "ASTRIXA_WEB3_ADDRESS", ""),
    timeoutMs: envInt(env, "ASTRIXA_WEB3_TIMEOUT_MS", DEFAULTS.timeoutMs),
  };

  const provider = rpcUrl !== ""
    ? createLiveProvider(env, config, authorize)
    : createLocalProvider(env, config);

  // Stated by the provider, not by each caller, so no builtin can quietly get a
  // different answer from the one the banner described.
  provider.verify = createLocalProvider(env, config).verify;

  return provider;
}

module.exports = {
  DEFAULTS,
  LOCAL_ONLY,
  Web3ProviderError,
  createProvider,
  fitsInI32,
  hexUtf8,
  rpcCall,
  truncateToI32,
  truncationNotice,
  I32_MAX_HEX,
};
