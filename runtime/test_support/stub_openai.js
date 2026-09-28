#!/usr/bin/env node

/**
 * A stand-in for an OpenAI-compatible provider, for testing the live path of
 * `runtime/ai_provider.js` without reaching a real API.
 *
 * The answers come from the command line, so a test can change what the "model"
 * says and check that the program's decision follows:
 *
 *     node stub_openai.js --port 8731 --classify negative --generate "looks fine"
 *
 * `--fail-with <status>` makes every endpoint answer that HTTP status, which is
 * how the tests check that a configured provider that cannot be reached produces
 * an error instead of a quiet fall back to the mock.
 *
 * It serves OpenAI's `/chat/completions` and `/embeddings` shapes, because a
 * stub that answered in its own format would not test the parsing.
 */

const http = require("http");

function parseArgs(argv) {
  const options = { port: 8731, generate: "stub generation", classify: "positive", embed: "0.5, 0.25" };
  for (let i = 0; i < argv.length; i += 2) {
    const flag = argv[i];
    const value = argv[i + 1];
    if (flag === "--port") options.port = Number.parseInt(value, 10);
    else if (flag === "--generate") options.generate = value;
    else if (flag === "--classify") options.classify = value;
    else if (flag === "--embed") options.embed = value;
    else if (flag === "--fail-with") options.failWith = Number.parseInt(value, 10);
    else if (flag === "--ready-file") options.readyFile = value;
  }
  return options;
}

const options = parseArgs(process.argv.slice(2));

/** Read a request body, so a handler can look at what the client actually sent. */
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

const server = http.createServer(async (req, res) => {
  const raw = await readBody(req);

  if (options.failWith) {
    send(res, options.failWith, {
      error: { message: `stub refused the request with ${options.failWith}` },
    });
    return;
  }

  let request;
  try {
    request = JSON.parse(raw);
  } catch (error) {
    send(res, 400, { error: { message: "request body was not JSON" } });
    return;
  }

  if (req.url.endsWith("/chat/completions")) {
    // Echo the last user message back for `generate`, and the configured label
    // for `classify`. A classify request is the one carrying the "reply with
    // exactly one word" system message, which is what distinguishes the two.
    const messages = Array.isArray(request.messages) ? request.messages : [];
    const system = messages.find((m) => m && m.role === "system");
    const lastUser = [...messages].reverse().find((m) => m && m.role === "user");
    const content = system ? options.classify : options.generate;

    send(res, 200, {
      id: "stub",
      object: "chat.completion",
      model: request.model,
      choices: [
        { index: 0, message: { role: "assistant", content }, finish_reason: "stop" },
      ],
      echo_user: lastUser ? lastUser.content : null,
    });
    return;
  }

  if (req.url.endsWith("/embeddings")) {
    send(res, 200, {
      object: "list",
      model: request.model,
      data: [{ object: "embedding", index: 0, embedding: options.embed.split(",").map(Number) }],
    });
    return;
  }

  send(res, 404, { error: { message: `no stub route for ${req.url}` } });
});

server.listen(options.port, "127.0.0.1", () => {
  // The port is bound before this fires, so a test that waits for the ready file
  // cannot race the listen and get a connection refused.
  //
  // The *actual* bound port is reported, not the one that was asked for. A test
  // passing `--port 0` gets whichever port the OS hands out, which removes the
  // window in which a port chosen by asking for an ephemeral one, releasing it,
  // and then binding it later would be taken by something else in between. That
  // window was real: it failed roughly one run in four, as a stub that never
  // reported itself listening.
  const bound = server.address().port;
  if (options.readyFile) {
    require("fs").writeFileSync(options.readyFile, String(bound));
  }
  console.log(`stub_openai listening on 127.0.0.1:${bound}`);
});
