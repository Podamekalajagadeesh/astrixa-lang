import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const runJs = path.join(root, 'runtime', 'run.js');

function tmp(name) { return path.join(os.tmpdir(), name); }
function writeWat(name, wat) { const p = tmp(name); fs.writeFileSync(p, wat, 'utf8'); return p; }
function runWat(wat, name) {
  const p = writeWat(name, wat);
  return spawnSync(process.execPath, [runJs, p], { encoding: 'utf8' });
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

test('valid ordinary NUL-terminated string prints', () => {
  const r = runWat(moduleWithPrint('i32.const 0', '(data (i32.const 0) "hello\\00")'), 'cstring-valid.wat');
  assert.equal(r.status, 0, r.stderr + r.stdout);
  assert.match(r.stdout, /hello\n/);
  assert.match(r.stdout, /Program completed/);
});

test('valid empty string prints empty line', () => {
  const r = runWat(moduleWithPrint('i32.const 5', '(data (i32.const 5) "\\00")'), 'cstring-empty.wat');
  assert.equal(r.status, 0, r.stderr + r.stdout);
  assert.match(r.stdout, /\n\n✅ Program completed/);
});

test('NUL terminator at final valid byte is accepted', () => {
  const r = runWat(`(module
  (import "env" "println_text" (func $println_text (param i32)))
  (memory (export "memory") 1)
  (func (export "main")
    (i32.store8 (i32.const 65535) (i32.const 0))
    i32.const 65535
    call $println_text)
)`, 'cstring-final-nul.wat');
  assert.equal(r.status, 0, r.stderr + r.stdout);
  assert.match(r.stdout, /Program completed/);
});

test('out-of-range pointer fails clearly', () => {
  const r = runWat(moduleWithPrint('i32.const 999999'), 'cstring-oob.wat');
  assert.notEqual(r.status, 0);
  assert.match(r.stderr + r.stdout, /Invalid string pointer: 999999 is out of linear memory bounds/);
  assert.doesNotMatch(r.stdout, /Program completed/);
});

test('negative i32 pointer fails clearly', () => {
  const r = runWat(moduleWithPrint('i32.const -1'), 'cstring-neg.wat');
  assert.notEqual(r.status, 0);
  assert.match(r.stderr + r.stdout, /Invalid string pointer: -1 \(expected non-negative i32 offset\)/);
  assert.doesNotMatch(r.stdout, /Program completed/);
});

test('unterminated string (no NUL before end of memory) fails clearly', () => {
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
)`, 'cstring-noterm.wat');
  assert.notEqual(r.status, 0);
  assert.match(r.stderr + r.stdout, /Invalid string pointer: missing NUL terminator before end of linear memory/);
  assert.doesNotMatch(r.stdout, /Program completed/);
});

test('unterminated string at final byte fails clearly', () => {
  const r = runWat(`(module
  (import "env" "println_text" (func $println_text (param i32)))
  (memory (export "memory") 1)
  (func (export "main")
    (i32.store8 (i32.const 65535) (i32.const 65))
    i32.const 65535
    call $println_text)
)`, 'cstring-noterm-final.wat');
  assert.notEqual(r.status, 0);
  assert.match(r.stderr + r.stdout, /Invalid string pointer: missing NUL terminator before end of linear memory/);
});

test('len() returns byte length for valid NUL-terminated string', () => {
  const r = runWat(`(module
  (import "env" "len" (func $len (param i32) (result i32)))
  (import "env" "println_int" (func $println_int (param i32)))
  (memory (export "memory") 1)
  (data (i32.const 0) "hello\\00")
  (func (export "main")
    i32.const 0
    call $len
    call $println_int)
)`, 'cstring-len-valid.wat');
  assert.equal(r.status, 0, r.stderr + r.stdout);
  assert.match(r.stdout, /5\n/);
});

test('len() returns 0 for valid empty string', () => {
  const r = runWat(`(module
  (import "env" "len" (func $len (param i32) (result i32)))
  (import "env" "println_int" (func $println_int (param i32)))
  (memory (export "memory") 1)
  (data (i32.const 8) "\\00")
  (func (export "main")
    i32.const 8
    call $len
    call $println_int)
)`, 'cstring-len-empty.wat');
  assert.equal(r.status, 0, r.stderr + r.stdout);
  assert.match(r.stdout, /0\n/);
});

test('len() rejects negative pointer', () => {
  const r = runWat(`(module
  (import "env" "len" (func $len (param i32) (result i32)))
  (import "env" "println_int" (func $println_int (param i32)))
  (memory (export "memory") 1)
  (func (export "main")
    i32.const -1
    call $len
    call $println_int)
)`, 'cstring-len-neg.wat');
  assert.notEqual(r.status, 0);
  assert.match(r.stderr + r.stdout, /Invalid string pointer: -1/);
});

test('len() rejects out-of-range pointer', () => {
  const r = runWat(`(module
  (import "env" "len" (func $len (param i32) (result i32)))
  (import "env" "println_int" (func $println_int (param i32)))
  (memory (export "memory") 1)
  (func (export "main")
    i32.const 999999
    call $len
    call $println_int)
)`, 'cstring-len-oob.wat');
  assert.notEqual(r.status, 0);
  assert.match(r.stderr + r.stdout, /Invalid string pointer: 999999 is out of linear memory bounds/);
});

test('len() rejects missing NUL terminator', () => {
  const r = runWat(`(module
  (import "env" "len" (func $len (param i32) (result i32)))
  (import "env" "println_int" (func $println_int (param i32)))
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
    call $len
    call $println_int)
)`, 'cstring-len-noterm.wat');
  assert.notEqual(r.status, 0);
  assert.match(r.stderr + r.stdout, /Invalid string pointer: missing NUL terminator before end of linear memory/);
});

test('web3_balance ptr==0 sentinel remains unaffected (no string read)', () => {
  const r = runWat(`(module
  (import "env" "web3_balance" (func $web3_balance (param i32) (result i32)))
  (import "env" "println_int" (func $println_int (param i32)))
  (memory (export "memory") 1)
  (func (export "main")
    i32.const 0
    call $web3_balance
    call $println_int)
)`, 'cstring-web3-balance-sentinel.wat');
  assert.equal(r.status, 0, r.stderr + r.stdout);
  assert.doesNotMatch(r.stderr + r.stdout, /Invalid string pointer/);
});

test('memory growth uses fresh buffer view (valid string after grow)', () => {
  const r = runWat(`(module
  (import "env" "println_text" (func $println_text (param i32)))
  (memory (export "memory") 1)
  (data (i32.const 0) "before\\00")
  (func (export "main")
    i32.const 0
    call $println_text
    (drop (memory.grow (i32.const 1)))
    (i32.store8 (i32.const 70000) (i32.const 111))
    (i32.store8 (i32.const 70001) (i32.const 107))
    (i32.store8 (i32.const 70002) (i32.const 0))
    i32.const 70000
    call $println_text)
)`, 'cstring-grow.wat');
  assert.equal(r.status, 0, r.stderr + r.stdout);
  assert.match(r.stdout, /before\nok\n/);
  assert.doesNotMatch(r.stderr + r.stdout, /Invalid string pointer/);
});
