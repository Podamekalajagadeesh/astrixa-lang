/**
 * ASTRIXA AI provider
 *
 * The three `ai.*` builtins used to return hardcoded strings, so a program that
 * printed a verdict was printing a constant that happened to be shaped like a
 * model's answer. This module separates the two cases that were being conflated:
 *
 *   - **live**  - an OpenAI-compatible HTTP endpoint is configured, and the
 *                 answer came from a model.
 *   - **mock**  - no endpoint is configured, and the answer came from here.
 *
 * The single rule that matters: **a configured provider never falls back to the
 * mock.** If a key is set and the call fails, the program fails. A silent
 * fallback would be the worst possible behaviour for a language sold on being
 * auditable - a workflow would approve a transaction on a fabricated verdict,
 * and the transcript would look exactly like one that consulted a real model.
 *
 * ## Configuration
 *
 * | Variable                    | Meaning                                    | Default                       |
 * | --------------------------- | ------------------------------------------ | ----------------------------- |
 * | `ASTRIXA_AI_API_KEY`        | Set to any non-empty value to go live      | unset (mock)                  |
 * | `ASTRIXA_AI_BASE_URL`       | OpenAI-compatible base, no trailing slash  | `https://api.openai.com/v1`   |
 * | `ASTRIXA_AI_MODEL`          | Chat model for `generate` / `classify`     | `gpt-4o-mini`                 |
 * | `ASTRIXA_AI_EMBED_MODEL`    | Embedding model for `embed`                | `text-embedding-3-small`      |
 * | `ASTRIXA_AI_CLASSIFY_LABELS`| Labels `classify` may answer with           | `positive,negative,neutral`   |
 * | `ASTRIXA_AI_TIMEOUT_MS`     | Per-request timeout                        | `15000`                       |
 * | `ASTRIXA_AI_MOCK_GENERATE`  | Mock text for `generate`                   | see `mockGenerate`            |
 * | `ASTRIXA_AI_MOCK_CLASSIFY`  | Mock label for `classify`                  | `positive`                    |
 *
 * `ASTRIXA_AI_MOCK_CLASSIFY` is the knob that makes the rejection path
 * reachable without a provider: run the flagship example with it set to
 * `negative` and the same program that printed `APPROVE` prints `REJECT`.
 *
 * ## Why a subprocess
 *
 * WebAssembly imports have to be synchronous, and this runtime is synchronous
 * inside the WASM call. There is no synchronous HTTP client in Node's standard
 * library, and `Atomics.wait` is rejected on the main thread, so the request is
 * made by `curl` and waited on. That is a real cost - a process per call - and
 * it is the reason a live call is opt-in behind an environment variable rather
 * than something every program pays for.
 */

const { execFileSync } = require("child_process");

const DEFAULTS = {
  baseUrl: "https://api.openai.com/v1",
  model: "gpt-4o-mini",
  embedModel: "text-embedding-3-small",
  classifyLabels: "positive,negative,neutral",
  timeoutMs: 15000,
};

/**
 * The text `mockGenerate` hands back.
 *
 * It quotes the prompt back, so a program that prints the result shows what it
 * actually asked. A fixed string with no trace of the input would make it easy
 * to believe a prompt had been processed when nothing had read it.
 */
function mockGenerate(prompt) {
  return `[AI Generated] Response to: "${prompt}"`;
}

/** The vector-shaped text `mockEmbed` hands back. */
function mockEmbed() {
  return "[0.1, 0.2, 0.3, ...]";
}

function envString(env, name, fallback) {
  const raw = env[name];
  if (typeof raw !== "string" || raw.trim() === "") return fallback;
  return raw.trim();
}

function envInt(env, name, fallback) {
  const raw = env[name];
  if (raw === undefined || String(raw).trim() === "") return fallback;
  const parsed = Number.parseInt(String(raw).trim(), 10);
  if (!Number.isFinite(parsed) || parsed <= 0) {
    throw new Error(`${name} must be a positive integer, got: ${raw}`);
  }
  return parsed;
}

/**
 * Strip the trailing slash so `${baseUrl}/chat/completions` cannot come out as
 * `.../v1//chat/completions`, which some compatible servers reject.
 */
function normalizeBaseUrl(baseUrl) {
  return baseUrl.replace(/\/+$/, "");
}

function truncate(text, limit = 200) {
  if (text.length <= limit) return text;
  return `${text.slice(0, limit)}...`;
}

/** Error carrying the provider detail, so a bad key is diagnosable. */
class AiProviderError extends Error {
  constructor(message) {
    super(message);
    this.name = "AiProviderError";
  }
}

/**
 * POST JSON to an OpenAI-compatible endpoint and return the parsed body.
 *
 * Throws {@link AiProviderError} on any failure - transport, non-2xx status, or
 * a body that is not the JSON that was expected. It never returns a partial or
 * invented result.
 */
function postJson(url, payload, { apiKey, timeoutMs }) {
  // `-w \n%{http_code}` appends the status after the body so the two can be
  // split without parsing the body first. A response body can contain anything,
  // including newlines, so the split has to come from the end.
  const args = [
    "--silent",
    "--show-error",
    "--request", "POST",
    "--max-time", String(Math.ceil(timeoutMs / 1000)),
    "--header", "Content-Type: application/json",
    "--header", `Authorization: Bearer ${apiKey}`,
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
    // The Authorization header is not in it, and the key is not interpolated
    // into the message, so this is safe to show.
    const detail = (error.stderr || "").toString().trim();
    const reason = detail || error.message;
    throw new AiProviderError(`request to ${url} failed: ${truncate(reason)}`);
  }

  const split = raw.lastIndexOf("\n");
  if (split === -1) {
    throw new AiProviderError(`no HTTP status in the response from ${url}`);
  }
  const body = raw.slice(0, split);
  const status = Number.parseInt(raw.slice(split + 1).trim(), 10);

  if (!Number.isFinite(status)) {
    throw new AiProviderError(`unreadable HTTP status from ${url}`);
  }
  if (status < 200 || status >= 300) {
    // The body of a 401 or a 404 is where the reason lives, so include it.
    // This is a provider's error text, not the request, so no key appears.
    throw new AiProviderError(
      `${url} returned HTTP ${status}: ${truncate(body.trim()) || "(empty body)"}`
    );
  }

  try {
    return JSON.parse(body);
  } catch (error) {
    throw new AiProviderError(
      `${url} returned a body that is not JSON: ${truncate(body.trim())}`
    );
  }
}

/** Body for `POST /chat/completions`. */
function buildChatRequest(messages, model) {
  return { model, messages };
}

/**
 * Pull the assistant text out of a chat completion.
 *
 * The path is checked one segment at a time rather than with optional chaining,
 * so a response shaped unlike the documented one produces a message naming the
 * segment that was missing instead of `undefined`.
 */
function parseChatCompletion(body) {
  const choices = body && body.choices;
  if (!Array.isArray(choices) || choices.length === 0) {
    throw new AiProviderError("chat completion had no choices");
  }
  const message = choices[0] && choices[0].message;
  if (!message || typeof message.content !== "string") {
    throw new AiProviderError("chat completion choice had no message.content");
  }
  return message.content;
}

/** Body for `POST /embeddings`. */
function buildEmbeddingRequest(text, model) {
  return { model, input: text };
}

/** Pull the vector out of an embeddings response, as the text the mock returns. */
function parseEmbedding(body) {
  const data = body && body.data;
  if (!Array.isArray(data) || data.length === 0) {
    throw new AiProviderError("embeddings response had no data");
  }
  const vector = data[0] && data[0].embedding;
  if (!Array.isArray(vector) || vector.length === 0) {
    throw new AiProviderError("embeddings response had no embedding vector");
  }
  return `[${vector.join(", ")}]`;
}

/** Body for the instruction that makes `classify` answer with one known label. */
function buildClassifyMessages(text, labels) {
  return [
    {
      role: "system",
      content:
        `Classify the text. Reply with exactly one word from this list and ` +
        `nothing else: ${labels.join(", ")}.`,
    },
    { role: "user", content: text },
  ];
}

/**
 * Reduce a model's answer to one of the configured labels.
 *
 * The comparison is case-insensitive and ignores surrounding punctuation,
 * because models add a trailing period and sometimes a capital letter even when
 * told not to. An answer that is not one of the labels is an error rather than
 * being passed through: a decision compared against `== "positive"` would
 * silently take the other branch, and the transcript would show a plausible
 * looking verdict that the program had no way to interpret.
 */
function matchLabel(answer, labels) {
  const cleaned = String(answer).trim().toLowerCase().replace(/[.!\s]+$/, "");
  const found = labels.find((label) => label.toLowerCase() === cleaned);
  if (found === undefined) {
    throw new AiProviderError(
      `classifier answered "${truncate(String(answer).trim(), 60)}", ` +
        `which is not one of: ${labels.join(", ")}`
    );
  }
  return found;
}

/**
 * Build the provider for a set of environment variables.
 *
 * @param {NodeJS.ProcessEnv} env
 * @param {(capability: string) => void} [authorize] called before each live
 *   request. `run_secure.js` passes its capability check here, so a module that
 *   cannot reach the network cannot be talked into trying.
 */
function createProvider(env = process.env, authorize = null) {
  const apiKey = envString(env, "ASTRIXA_AI_API_KEY", "");
  const live = apiKey !== "";

  const config = {
    baseUrl: normalizeBaseUrl(envString(env, "ASTRIXA_AI_BASE_URL", DEFAULTS.baseUrl)),
    model: envString(env, "ASTRIXA_AI_MODEL", DEFAULTS.model),
    embedModel: envString(env, "ASTRIXA_AI_EMBED_MODEL", DEFAULTS.embedModel),
    labels: envString(env, "ASTRIXA_AI_CLASSIFY_LABELS", DEFAULTS.classifyLabels)
      .split(",")
      .map((label) => label.trim())
      .filter((label) => label !== ""),
    timeoutMs: envInt(env, "ASTRIXA_AI_TIMEOUT_MS", DEFAULTS.timeoutMs),
  };

  if (config.labels.length === 0) {
    throw new Error("ASTRIXA_AI_CLASSIFY_LABELS left no labels after splitting");
  }

  if (!live) {
    const mockClassify = envString(env, "ASTRIXA_AI_MOCK_CLASSIFY", "positive");
    const mockGenerateText = envString(
      env,
      "ASTRIXA_AI_MOCK_GENERATE",
      mockGenerate("{prompt}")
    );

    return {
      mode: "mock",
      config,
      /** Whether answering needs the network, for the capability check. */
      needsNetwork: false,

      generate(prompt) {
        // The default quotes the prompt back; an overridden mock does not have
        // to, so the placeholder is filled in either way.
        return Buffer.from(mockGenerateText.replace("{prompt}", prompt), "utf-8");
      },

      embed() {
        return Buffer.from(mockEmbed(), "utf-8");
      },

      classify() {
        // Deliberately ignores its argument: the point of the override is to
        // make the label a constant the caller chose, which is how the
        // rejection path is reachable without a provider.
        return Buffer.from(mockClassify, "utf-8");
      },

      describe() {
        return `mock (no ASTRIXA_AI_API_KEY set; answers are constants from this process)`;
      },
    };
  }

  const endpoint = (name) => `${config.baseUrl}/${name}`;

  const authorizeLive = () => {
    if (authorize) authorize("net.http");
  };

  return {
    mode: "live",
    config,
    needsNetwork: true,

    generate(prompt) {
      authorizeLive();
      const body = postJson(endpoint("chat/completions"), buildChatRequest(
        [{ role: "user", content: prompt }],
        config.model
      ), { apiKey, timeoutMs: config.timeoutMs });
      return Buffer.from(parseChatCompletion(body), "utf-8");
    },

    embed(text) {
      authorizeLive();
      const body = postJson(endpoint("embeddings"),
        buildEmbeddingRequest(text, config.embedModel),
        { apiKey, timeoutMs: config.timeoutMs });
      return Buffer.from(parseEmbedding(body), "utf-8");
    },

    classify(text) {
      authorizeLive();
      const body = postJson(endpoint("chat/completions"),
        buildChatRequest(buildClassifyMessages(text, config.labels), config.model),
        { apiKey, timeoutMs: config.timeoutMs });
      const answer = parseChatCompletion(body);
      return Buffer.from(matchLabel(answer, config.labels), "utf-8");
    },

    describe() {
      return `live (${config.baseUrl}, model ${config.model})`;
    },
  };
}

module.exports = {
  AiProviderError,
  DEFAULTS,
  buildChatRequest,
  buildClassifyMessages,
  buildEmbeddingRequest,
  createProvider,
  matchLabel,
  mockEmbed,
  mockGenerate,
  normalizeBaseUrl,
  parseChatCompletion,
  parseEmbedding,
  postJson,
};
