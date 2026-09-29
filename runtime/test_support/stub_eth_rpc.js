#!/usr/bin/env node

/**
 * A stand-in for a JSON-RPC node, for testing the live path of
 * `runtime/web3_provider.js` without reaching a chain.
 *
 * The answers come from the command line, so a test can change what the "chain"
 * says and check that the program's decision follows:
 *
 *     node stub_eth_rpc.js --port 8731 --balance 0xde0b6b3a7640000 --account 0xabc...
 *
 * `--fail-with <status>` makes every method answer that HTTP status, which is how
 * the tests check that a configured provider that cannot be reached produces an
 * error instead of a quiet fall back to the local answers.
 *
 * `--rpc-error <message>` answers HTTP 200 with a JSON-RPC `error` object, which
 * is the shape a node uses for "I understood you and I am refusing" - as opposed
 * to a transport failure. Both have to produce an error, and they are different
 * code paths.
 *
 * It speaks real JSON-RPC 2.0 and the standard `eth_*` method names, because a
 * stub answering in its own dialect would not test the request the provider
 * actually sends.
 */

const http = require("http");

function parseArgs(argv) {
  const options = {
    port: 8731,
    balance: "0xde0b6b3a7640000", // 1 ETH in wei, the value a real node reports
    account: "0x1111111111111111111111111111111111111111",
    signature: "0xstub-signature",
    sendHash: "0x2222222222222222222222222222222222222222222222222222222222222222",
  };
  for (let i = 0; i < argv.length; i += 2) {
    const flag = argv[i];
    const value = argv[i + 1];
    if (flag === "--port") options.port = Number.parseInt(value, 10);
    else if (flag === "--balance") options.balance = value;
    else if (flag === "--account") options.account = value;
    else if (flag === "--signature") options.signature = value;
    else if (flag === "--send-hash") options.sendHash = value;
    else if (flag === "--fail-with") options.failWith = Number.parseInt(value, 10);
    else if (flag === "--rpc-error") options.rpcError = value;
    else if (flag === "--ready-file") options.readyFile = value;
  }
  return options;
}

const options = parseArgs(process.argv.slice(2));

/** Read a request body, so a handler can see what the client actually sent. */
function readBody(req) {
  return new Promise((resolve) => {
    let data = "";
    req.on("data", (chunk) => {
      data += chunk;
    });
    req.on("end", () => resolve(data));
  });
}

function send(res, status, payload) {
  const body = JSON.stringify(payload);
  res.writeHead(status, { "Content-Type": "application/json" });
  res.end(body);
}

/** Decode the `0x…` hex a node expects back into text, for echoing. */
function hexToText(value) {
  if (typeof value !== "string" || !value.startsWith("0x")) return "";
  try {
    return Buffer.from(value.slice(2), "hex").toString("utf-8");
  } catch {
    return "";
  }
}

const server = http.createServer(async (req, res) => {
  const raw = await readBody(req);

  if (options.failWith) {
    send(res, options.failWith, {
      jsonrpc: "2.0",
      id: 1,
      error: { code: -32000, message: `stub refused the request with ${options.failWith}` },
    });
    return;
  }

  let request;
  try {
    request = JSON.parse(raw);
  } catch {
    send(res, 400, {
      jsonrpc: "2.0",
      id: 1,
      error: { code: -32700, message: "request body was not JSON" },
    });
    return;
  }

  const id = request && request.id !== undefined ? request.id : 1;

  if (options.rpcError) {
    send(res, 200, {
      jsonrpc: "2.0",
      id,
      error: { code: -32000, message: options.rpcError },
    });
    return;
  }

  const params = request && Array.isArray(request.params) ? request.params : [];
  const ok = (result) => send(res, 200, { jsonrpc: "2.0", id, result });
  void params;

  switch (request && request.method) {
    case "eth_accounts":
      ok([options.account]);
      return;
    case "eth_getBalance":
      // A bare 0x quantity, because that is what a real node returns and the
      // provider parses it as one. A test that needs to know which address was
      // asked about sets a distinct balance per account instead of asking the
      // stub to echo.
      ok(options.balance);
      return;
    case "personal_sign":
      ok(options.signature);
      return;
    case "web3_sha3":
      // Not a real Keccak. The provider reports whether its answer is
      // approximate, and a test asserts on that flag rather than on the digest,
      // so computing a genuine Keccak-256 here would add a dependency without
      // testing anything the flag does not already cover.
      ok("0x" + require("crypto").createHash("sha3-256").update(hexToText(params[0])).digest("hex"));
      return;
    case "eth_sendTransaction":
      ok(options.sendHash);
      return;
    default:
      send(res, 200, {
        jsonrpc: "2.0",
        id,
        error: { code: -32601, message: `stub has no method ${request && request.method}` },
      });
  }
});

server.listen(options.port, "127.0.0.1", () => {
  // The *actual* bound port is reported, not the one that was asked for. A test
  // passing `--port 0` gets whichever port the OS hands out, which removes the
  // window in which a port chosen by asking for an ephemeral one, releasing it,
  // and then binding it later would be taken by something else in between. That
  // window was real for `stub_openai`: it failed roughly one run in four.
  const bound = server.address().port;
  if (options.readyFile) {
    require("fs").writeFileSync(options.readyFile, String(bound));
  }
  console.log(`stub_eth_rpc listening on 127.0.0.1:${bound}`);
});
