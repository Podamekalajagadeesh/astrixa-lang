import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const runJs = path.join(root, 'runtime', 'run_contract.js');

function tmp(name) { return path.join(os.tmpdir(), name); }
function writeWat(name, wat) { const p = tmp(name); fs.writeFileSync(p, wat, 'utf8'); return p; }
function runWat(wat, name, args = []) {
  const p = writeWat(name, wat);
  return spawnSync(process.execPath, [runJs, p, 'main', '[]', '--quiet', 'true', ...args], { encoding: 'utf8' });
}
function runWatAllowFail(wat, name, args = []) {
  const p = writeWat(name, wat);
  return spawnSync(process.execPath, [runJs, p, 'main', '[]', '--quiet', 'true', ...args], { encoding: 'utf8' });
}
function parseOut(r) {
  const text = (r.stdout || '');
  const start = text.indexOf('{');
  return JSON.parse(text.slice(start));
}

function moduleMain(body, extra = '') {
  return `(module
  (import "env" "println_text" (func $println_text (param i32)))
  (import "env" "emit" (func $emit (param i32)))
  (memory (export "memory") 1)
  ${extra}
  (func (export "main") (param i32 i32 i32 i32 i32 i32 i32 i32) (result i32)
    ${body}
    i32.const 0)
)`;
}

test('contract: valid ordinary NUL-terminated string works', () => {
  const r = runWat(moduleMain('i32.const 0\n    call $println_text', '(data (i32.const 0) "hello\\00")'), 'ct-cstr-valid.wat');
  assert.equal(r.status, 0, r.stderr + r.stdout);
  const out = parseOut(r);
  assert.equal(out.ok, true);
});

test('contract: valid empty string works', () => {
  const r = runWat(moduleMain('i32.const 5\n    call $println_text', '(data (i32.const 5) "\\00")'), 'ct-cstr-empty.wat');
  assert.equal(r.status, 0, r.stderr + r.stdout);
  const out = parseOut(r);
  assert.equal(out.ok, true);
});

test('contract: NUL terminator at final valid byte works', () => {
  const r = runWat(moduleMain('(i32.store8 (i32.const 65535) (i32.const 0))\n    i32.const 65535\n    call $println_text'), 'ct-cstr-final.wat');
  assert.equal(r.status, 0, r.stderr + r.stdout);
  const out = parseOut(r);
  assert.equal(out.ok, true);
});

test('contract: out-of-range pointer fails clearly', () => {
  const r = runWatAllowFail(moduleMain('i32.const 999999\n    call $println_text'), 'ct-cstr-oob.wat');
  const out = parseOut(r);
  assert.equal(out.ok, false);
  assert.match(String(out.error), /Invalid string pointer: 999999 is out of linear memory bounds/);
});

test('contract: negative i32 pointer fails clearly', () => {
  const r = runWatAllowFail(moduleMain('i32.const -1\n    call $println_text'), 'ct-cstr-neg.wat');
  const out = parseOut(r);
  assert.equal(out.ok, false);
  assert.match(String(out.error), /Invalid string pointer: -1 \(expected non-negative i32 offset\)/);
});

test('contract: missing NUL terminator fails clearly', () => {
  const r = runWatAllowFail(`(module
  (import "env" "println_text" (func $println_text (param i32)))
  (memory (export "memory") 1)
  (func (export "main") (param i32 i32 i32 i32 i32 i32 i32 i32) (result i32)
    (local $i i32)
    (loop $fill
      local.get $i
      i32.const 65536
      i32.lt_u
      if
        local.get $i
        i32.const 65
        i32.store8
        local.get $i
        i32.const 1
        i32.add
        local.set $i
        br $fill
      end
    )
    i32.const 0
    call $println_text
    i32.const 0)
)`, 'ct-cstr-noterm.wat');
  const out = parseOut(r);
  assert.equal(out.ok, false);
  assert.match(String(out.error), /Invalid string pointer: missing NUL terminator before end of linear memory/);
});

test('contract: memory growth uses fresh buffer view', () => {
  const r = runWat(moduleMain(`(drop (memory.grow (i32.const 1)))
    (i32.store8 (i32.const 70000) (i32.const 111))
    (i32.store8 (i32.const 70001) (i32.const 107))
    (i32.store8 (i32.const 70002) (i32.const 0))
    i32.const 70000
    call $println_text`), 'ct-cstr-grow.wat');
  assert.equal(r.status, 0, r.stderr + r.stdout);
  const out = parseOut(r);
  assert.equal(out.ok, true);
});

test('contract: emit malformed pointer is non-fatal and preserves raw pointer', () => {
  const r = runWat(moduleMain(`i32.const 999999
    call $emit`), 'ct-cstr-emit-bad.wat');
  assert.equal(r.status, 0, r.stderr + r.stdout);
  const out = parseOut(r);
  assert.equal(out.ok, true, JSON.stringify(out));
  assert.equal(out.events.length, 1);
  assert.equal(out.events[0].ptr, 999999);
  assert.equal(out.events[0].msg, '');
});

test('contract: emit negative pointer is non-fatal and preserves raw pointer', () => {
  const r = runWat(moduleMain(`i32.const -1
    call $emit`), 'ct-cstr-emit-neg.wat');
  assert.equal(r.status, 0, r.stderr + r.stdout);
  const out = parseOut(r);
  assert.equal(out.ok, true, JSON.stringify(out));
  assert.equal(out.events.length, 1);
  assert.equal(out.events[0].ptr, -1);
  assert.equal(out.events[0].msg, '');
});
