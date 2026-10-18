// Verify the browser playground against a real browser.
//
// The old `examples/playground.html` looked like a working playground and was
// not: its Run button counted lines and `fn`/`let` with regular expressions and
// echoed the text inside `print("...")`, so it reported "Compilation successful"
// on a program with a syntax error. Nothing in the repository could catch that,
// because nothing executed the page.
//
// This drives the real page in headless Chrome and asserts on what it shows.
//
//   node scripts/verify_playground.mjs
//
// Needs the playground built (`scripts/build_playground.sh`) and a Chrome that
// puppeteer can find. Set CHROME_PATH to point at a specific binary.

import { createServer } from 'http';
import { readFile } from 'fs/promises';
import { existsSync } from 'fs';
import { extname, join, normalize } from 'path';

const ROOT = new URL('..', import.meta.url).pathname;
const PORT = 8731;
const PAGE = `http://127.0.0.1:${PORT}/`;

const TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.wasm': 'application/wasm',
  '.json': 'application/json',
};

function serve() {
  const server = createServer(async (req, res) => {
    const path = decodeURIComponent(req.url.split('?')[0]);
    const file = join(ROOT, 'playground', normalize(path === '/' ? '/index.html' : path));
    try {
      const body = await readFile(file);
      res.writeHead(200, { 'Content-Type': TYPES[extname(file)] || 'application/octet-stream' });
      res.end(body);
    } catch {
      res.writeHead(404).end('not found');
    }
  });
  return new Promise((resolve) => server.listen(PORT, '127.0.0.1', () => resolve(server)));
}

let failures = 0;
function check(label, actual, expected) {
  const ok = actual === expected;
  if (!ok) failures += 1;
  console.log(`${ok ? '  ok  ' : '  FAIL'} ${label}`);
  if (!ok) {
    console.log(`        expected: ${JSON.stringify(expected)}`);
    console.log(`        actual:   ${JSON.stringify(actual)}`);
  }
}

const server = await serve();

// `puppeteer-core` rather than `puppeteer`: the full package downloads its own
// Chrome, which is a large extra dependency for a job that already has a browser
// on the runner. CHROME_PATH points at it.
const moduleName = process.env.CHROME_PATH ? 'puppeteer-core' : 'puppeteer';
const puppeteer = (await import(moduleName)).default;
const browser = await puppeteer.launch({
  headless: true,
  ...(process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : {}),
});

try {
  const page = await browser.newPage();
  const pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(String(e)));

  await page.goto(PAGE, { waitUntil: 'networkidle0' });
  await page.waitForFunction("document.getElementById('status').textContent !== 'loading compiler…'", {
    timeout: 30000,
  });

  console.log('the page loads the compiler');
  check('status is ready', await page.$eval('#status', (e) => e.textContent), 'ready');
  // A semver pre-release suffix is allowed. The page prints `v` plus whatever the
  // compiler reports, and the tree is on `0.2.0-dev`, so a pattern demanding
  // exactly three numeric components rejected a version that is entirely correct.
  check('a version is reported', /^v\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/.test(await page.$eval('#version', (e) => e.textContent)), true);

  // Helper: put source in the editor, click Run, wait, return what the page shows.
  const runSource = async (source) => {
    await page.$eval('#source', (el, value) => { el.value = value; }, source);
    await page.click('#run');
    await page.waitForFunction(
      "!document.getElementById('run').disabled",
      { timeout: 30000 }
    );
    return {
      output: await page.$eval('#output', (e) => e.textContent),
      status: await page.$eval('#status', (e) => e.textContent),
    };
  };

  console.log('a valid program compiles and prints what it prints');
  {
    const { output, status } = await runSource('fn main {\n  print("hello")\n  println(41 + 1)\n}');
    check('output', output, 'hello\n42');
    check('status reports success', /^compiled and ran in \d+ ms · \d+ bytes$/.test(status), true);
  }

  // The property the whole project rests on: the decision follows the answer the
  // classifier gave, rather than a transcript written into the program.
  const AI_PROGRAM = `fn apply_classifier_verdict(score, flagged) {
  if flagged == 0 {
    return score
  }
  return score - 30
}

fn main {
  let base_score = 90
  let assessment = ai.classify("routine payroll transfer")
  let flagged = 0
  if assessment != "positive" {
    flagged = 1
  }
  let score = apply_classifier_verdict(base_score, flagged)
  println(assessment)
  println(score)
  if score > 75 {
    println("APPROVE")
  } else {
    println("REJECT")
  }
}`;

  console.log('the decision follows the classifier verdict');
  for (const [verdict, score, decision] of [
    ['positive', '90', 'APPROVE'],
    ['suspicious', '60', 'REJECT'],
  ]) {
    await page.select('#verdict', verdict);
    const { output } = await runSource(AI_PROGRAM);
    const lines = output.split('\n').filter((l) => !l.startsWith('[ai.classify]'));
    check(`${verdict}: verdict`, lines[0], verdict);
    check(`${verdict}: score`, lines[1], score);
    check(`${verdict}: decision`, lines[2], decision);
  }

  // The specific failure the mock had: a syntax error reported as success.
  console.log('a program that cannot compile is reported as an error');
  // This used to be `for i in 0..3 { println(i) }`, which was a syntax error only
  // while a `for` body had to be a block. `for` loops take a single statement
  // now, so that program is valid, and the check passed for months against a
  // stale compiler bundle in playground/static/ that predated the feature. The
  // program here is an unclosed brace, which no feature makes legal.
  {
    const { output, status } = await runSource('fn main {\n  let n = 1\n  println(n)\n');
    check('mentions the syntax error', /^SyntaxError/.test(output), true);
    check('does not claim success', output.includes('Compilation successful'), false);
    check('status is failed', status, 'failed');
  }

  // A `for` loop, positively. The check above used to be the only exercise of
  // this syntax, and it asserted the opposite result, so the playground has no
  // proof that a `for` loop runs there.
  {
    const { output, status } = await runSource(
      'fn main {\n  let t = 0\n  for i in 0..4 {\n    t = t + i\n  }\n  println(t)\n}'
    );
    check('a for loop runs in the page', output.trim().split('\n').pop(), '6');
    // Only the shape of the status, not the byte count: the module's size is an
    // implementation detail that moves with any codegen change, and asserting it
    // would make this check fail for a reason that has nothing to do with the
    // `for` loop it is here to prove works.
    check('a for loop is not an error', /^compiled and ran/.test(status), true);
  }

  {
    const { output, status } = await runSource('fn main {\n  let x: i64 = 5\n  println(x)\n}');
    // A `Type` error, not a `Syntax` one. `i64` is not one of the five primitive
    // names, and it is not a declared record either - but the parser cannot tell
    // a record name from a typo, because a record may be declared after the
    // annotation that names it, so the decision moved to the type checker. What
    // matters here is that it is refused, and that the message names the type.
    check('a type annotation is rejected', /^(Syntax|Type)Error/.test(output), true);
    check('the message names the type', output.includes('i64'), true);
    check('a bad annotation does not claim success', output.includes('Compilation successful'), false);
    check('a bad annotation fails to run', status, 'failed');
  }

  // Two programs that used to compile to a valid module and run, producing
  // output that looked like the feature was there. Neither produced anything
  // resembling a contract or a working function; the compiler just skipped the
  // parts it could not read. Neither was caught by the compiler's own tests
  // either, because the resulting module was valid WebAssembly - validity is not
  // correctness.
  //
  // `contract C { fn f() {} }` used to compile to the same module as `fn f() {}`
  // at the top level, with `contract` and the braces walked past as unrecognised
  // tokens. And `-> int` left a function with no body, so every function written
  // that way compiled to `i32.const 0; return` - a library where add(2,3) was 0.
  //
  // The contract one still fails, and it says the contract language is absent
  // rather than reporting a stray word: a playground that compiles a
  // contract-shaped program is showing the user a success they cannot rely on.
  //
  // `-> int` was repaired the other way round. RFC 0008 implemented the
  // annotation and checks the body against it, so what it has to become here is
  // the pair below: the annotation working when it is right, and refused when it
  // is not. The second half is the one that matters. An annotation that parses
  // and is never checked is the same false success this file exists to catch —
  // it is what the first version of these checks was written against, when `-> int`
  // was still a word the parser walked past.
  {
    const { output, status } = await runSource(
      'contract C {\n  fn transfer(to, amount) {\n    println(42)\n  }\n}\nfn main {\n  transfer(1, 2)\n}'
    );
    check('a contract is rejected', /^SyntaxError/.test(output), true);
    check('the contract error names the word', output.includes('contract'), true);
    check('the contract error says the language is absent', output.includes('no contract language'), true);
    check('a contract does not claim success', output.includes('Compilation successful'), false);
    check('a contract fails to run', status, 'failed');
  }

  {
    const { output, status } = await runSource(
      'fn add(a: int, b: int) -> int {\n  return a + b\n}\nfn main {\n  println(add(2, 3))\n}'
    );
    check('a correct return type annotation compiles', /^compiled and ran/.test(status), true);
    check('the annotated function returns its value', output.trim().split('\n').pop(), '5');
    // The bug RFC 0008 closed: every `-> int` function compiled to
    // `i32.const 0; return`, so add(2,3) was 0 and the library looked usable.
    check('it does not fall back to 0', output.includes('\n0'), false);
  }

  {
    const { output, status } = await runSource(
      'fn add(a: int, b: int) -> int {\n  return "text"\n}\nfn main {\n  println(add(2, 3))\n}'
    );
    check('a mismatched return type is rejected', /^(Syntax|Type)Error/.test(output), true);
    check('the message names both types', output.includes('Int') && output.includes('String'), true);
    check('a mismatched return type does not claim success', output.includes('Compilation successful'), false);
    check('a mismatched return type fails to run', status, 'failed');
  }

  // The counterpart to the annotations above, and the reason they are worth
  // checking: the same program without an annotation must still work here.
  // Otherwise the rejections above would pass on a compiler that rejects
  // everything.
  {
    const { output, status } = await runSource(
      'fn add(a: int, b: int) {\n  return a + b\n}\nfn main {\n  println(add(2, 3))\n}'
    );
    check('the same function without an annotation runs', output.trim().split('\n').pop(), '5');
    check('and is not an error', /^compiled and ran/.test(status), true);
  }

  {
    const { output, status } = await runSource('fn main {\n  let s = json.parse("{}")\n  println(s)\n}');
    check('an unimplemented stdlib call is rejected', /^TypeError/.test(output), true);
  }

  // RFC 0011 §5.1 added `exit` to the CORE import set this page provides.
  // Before it, the program below compiled and then died at instantiation with
  // a LinkError naming `env.exit`. The browser cannot exit the way a Node
  // process does, so the page stops the module and reports the code: the
  // output must end at the exit line, and `after` must never appear.
  {
    const { output, status } = await runSource(
      'fn main {\n  println("before")\n  exit(0)\n  println("after")\n}'
    );
    check('exit ends the program in the page', output, 'before\n🔚 Program exited with code: 0');
    check('the exit code is reported', status, 'exited with code 0');
  }


  console.log('the page has no uncaught errors');
  // Compared as a length, not by identity: two empty arrays are never `===`.
  check('no page errors', pageErrors.length, 0);
  if (pageErrors.length) console.log('        ' + pageErrors.join('\n        '));
} finally {
  await browser.close();
  server.close();
}

console.log(failures === 0 ? '\nplayground verified' : `\n${failures} check(s) failed`);
process.exit(failures === 0 ? 0 : 1);
