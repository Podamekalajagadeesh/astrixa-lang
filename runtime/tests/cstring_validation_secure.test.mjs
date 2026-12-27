import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const runJs = path.join(root, 'runtime', 'run_secure.js');

function tmp(name) { return path.join(os.tmpdir(), name); }
function writeWat(name, wat) { const p = tmp(name); fs.writeFileSync(p, wat, 'utf8'); return p; }
function runWat(wat, name, env = {}) {
  const p = writeWat(name, wat);
  return spawnSync(process.execPath, [runJs, p], { encoding: 'utf8', env: { ...process.env, ...env } });
}

function moduleWithPrint(ptrExpr, extra = '') {
  return `(module
  (import "env" "println_text" (func $println_text (param i32)))
  (memory (export "memory") 1)
  ${extra}
  (func (export "main")
    ${ptrExpr}
    call $println_text)
)`;
}

test('secure: valid ordinary NUL-terminated string prints', () => {
  const r = runWat(moduleWithPrint('i32.const 0', '(data (i32.const 0) "hello\\00")'), 'sec-cstr-valid.wat');
  assert.equal(r.status, 0, r.stderr + r.stdout);
  assert.match(r.stdout, /hello\n/);
});

test('secure: valid empty string prints empty line', () => {
  const r = runWat(moduleWithPrint('i32.const 5', '(data (i32.const 5) "\\00")'), 'sec-cstr-empty.wat');
  assert.equal(r.status, 0, r.stderr + r.stdout);
  assert.match(r.stdout, /\n\n/);
});

test('secure: NUL terminator at final valid byte is accepted', () => {
  const r = runWat(`(module
  (import "env" "println_text" (func $println_text (param i32)))
  (memory (export "memory") 1)
  (func (export "main")
    (i32.store8 (i32.const 65535) (i32.const 0))
    i32.const 65535
    call $println_text)
)`, 'sec-cstr-final-nul.wat');
  assert.equal(r.status, 0, r.stderr + r.stdout);
});

test('secure: out-of-range pointer fails with MEM_BOUNDS', () => {
  const r = runWat(moduleWithPrint('i32.const 999999'), 'sec-cstr-oob.wat');
  assert.notEqual(r.status, 0);
  assert.match(r.stderr + r.stdout, /SecurityError/);
  assert.match(r.stderr + r.stdout, /Memory access out of bounds/);
});

test('secure: negative i32 pointer fails with MEM_BOUNDS', () => {
  const r = runWat(moduleWithPrint('i32.const -1'), 'sec-cstr-neg.wat');
  assert.notEqual(r.status, 0);
  assert.match(r.stderr + r.stdout, /SecurityError/);
  assert.match(r.stderr + r.stdout, /Memory access out of bounds/);
});

test('secure: missing NUL terminator fails with MEM_BOUNDS', () => {
  const r = runWat(`(module
  (import "env" "println_text" (func $println_text (param i32)))
  (memory (export "memory") 1)
  (func (export "main")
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
    call $println_text)
)`, 'sec-cstr-noterm.wat');
  assert.notEqual(r.status, 0);
  assert.match(r.stderr + r.stdout, /SecurityError/);
  assert.match(r.stderr + r.stdout, /Memory access out of bounds/);
});

test('secure: memory growth uses fresh buffer view (valid string after grow)', () => {
  const r = runWat(`(module
  (import "env" "println_text" (func $println_text (param i32)))
  (memory (export "memory") 1)
  (func (export "main")
    (drop (memory.grow (i32.const 1)))
    (i32.store8 (i32.const 70000) (i32.const 111))
    (i32.store8 (i32.const 70001) (i32.const 107))
    (i32.store8 (i32.const 70002) (i32.const 0))
    i32.const 70000
    call $println_text)
)`, 'sec-cstr-grow.wat');
  assert.equal(r.status, 0, r.stderr + r.stdout);
  assert.match(r.stdout, /ok\n/);
});
