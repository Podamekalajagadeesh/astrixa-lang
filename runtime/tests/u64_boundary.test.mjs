import test from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import path from 'node:path';

const require = createRequire(import.meta.url);
const root = path.resolve(path.dirname(new URL(import.meta.url).pathname), '../..');
const u64 = require(path.join(root, 'runtime/u64_boundary.js'));

const {
  U64_MAX,
  U64_MIN,
  U64BoundaryError,
  validateU64BigInt,
  u64ToI64Carrier,
  i64CarrierToU64,
  parseU64DecimalString,
  formatU64DecimalString,
} = u64;

const V0 = 0n;
const V1 = 1n;
const V_2P63_MINUS_1 = 9223372036854775807n; // 2^63 - 1
const V_2P63 = 9223372036854775808n;          // 2^63
const V_MAX = 18446744073709551615n;          // 2^64 - 1

function expectInvalid(fn, msgPart) {
  let err;
  assert.throws(() => { try { fn(); } catch (e) { err = e; throw e; } }, (e) => e instanceof U64BoundaryError || e instanceof TypeError);
  assert.equal(err.code, 'invalid-abi-data');
  assert.equal(err.category, 'invalid-abi-data');
  if (msgPart) assert.match(err.message, msgPart);
  return err;
}

test('constants', () => {
  assert.equal(U64_MIN, 0n);
  assert.equal(U64_MAX, V_MAX);
});

test('validateU64BigInt accepts canonical boundary values', () => {
  for (const v of [V0, V1, V_2P63_MINUS_1, V_2P63, V_MAX]) {
    assert.equal(validateU64BigInt(v), v);
  }
});

test('validateU64BigInt rejects JS Number inputs', () => {
  for (const v of [0, 1, -1, 9007199254740991, 9223372036854775808, NaN, Infinity, -Infinity]) {
    expectInvalid(() => validateU64BigInt(v), /BigInt/);
  }
});

test('validateU64BigInt rejects negative BigInt', () => {
  expectInvalid(() => validateU64BigInt(-1n), /negative/);
  expectInvalid(() => validateU64BigInt(-9223372036854775808n), /negative/);
});

test('validateU64BigInt rejects U64 overflow', () => {
  expectInvalid(() => validateU64BigInt(V_MAX + 1n), /exceeds/);
  expectInvalid(() => validateU64BigInt(1n << 64n), /exceeds/);
});

test('validateU64BigInt rejects null/undefined/non-bigint types', () => {
  for (const v of [null, undefined, '1', '0', true, false, {}, []]) {
    expectInvalid(() => validateU64BigInt(v), /BigInt/);
  }
});

test('u64ToI64Carrier converts validated unsigned U64 to signed i64 carrier', () => {
  assert.equal(u64ToI64Carrier(V0), 0n);
  assert.equal(u64ToI64Carrier(V1), 1n);
  assert.equal(u64ToI64Carrier(V_2P63_MINUS_1), 9223372036854775807n);
  assert.equal(u64ToI64Carrier(V_2P63), -9223372036854775808n);
  assert.equal(u64ToI64Carrier(V_MAX), -1n);
});

test('u64ToI64Carrier rejects invalid public inputs before conversion', () => {
  expectInvalid(() => u64ToI64Carrier(-1n), /negative/);
  expectInvalid(() => u64ToI64Carrier(V_MAX + 1n), /exceeds/);
  expectInvalid(() => u64ToI64Carrier(1), /BigInt/);
  expectInvalid(() => u64ToI64Carrier('1'), /BigInt/);
  expectInvalid(() => u64ToI64Carrier(null), /BigInt/);
  expectInvalid(() => u64ToI64Carrier(undefined), /BigInt/);
});

test('i64CarrierToU64 normalizes signed i64 carriers to unsigned U64', () => {
  assert.equal(i64CarrierToU64(0n), 0n);
  assert.equal(i64CarrierToU64(1n), 1n);
  assert.equal(i64CarrierToU64(9223372036854775807n), V_2P63_MINUS_1);
  assert.equal(i64CarrierToU64(-9223372036854775808n), V_2P63);
  assert.equal(i64CarrierToU64(-1n), V_MAX);
});

test('i64CarrierToU64 handles negative signed i64 carriers', () => {
  assert.equal(i64CarrierToU64(-1n), 18446744073709551615n);
  assert.equal(i64CarrierToU64(-2n), 18446744073709551614n);
  assert.equal(i64CarrierToU64(-9223372036854775808n), 9223372036854775808n);
});

test('i64CarrierToU64 rejects non-BigInt carriers', () => {
  for (const v of [0, 1, -1, '0', null, undefined]) {
    expectInvalid(() => i64CarrierToU64(v), /BigInt/);
  }
});

test('round-trip U64 -> i64 carrier -> U64 for boundary values', () => {
  for (const v of [V0, V1, V_2P63_MINUS_1, V_2P63, V_MAX]) {
    const carrier = u64ToI64Carrier(v);
    const back = i64CarrierToU64(carrier);
    assert.equal(back, v);
  }
});

test('round-trip preserves full unsigned range semantics for representative values', () => {
  const values = [0n, 1n, 2n, 255n, 2n ** 32n - 1n, 2n ** 32n, V_2P63_MINUS_1, V_2P63, V_2P63 + 1n, V_MAX - 1n, V_MAX];
  for (const v of values) {
    assert.equal(i64CarrierToU64(u64ToI64Carrier(v)), v);
  }
});

test('parseU64DecimalString parses canonical decimal strings', () => {
  assert.equal(parseU64DecimalString('0'), 0n);
  assert.equal(parseU64DecimalString('1'), 1n);
  assert.equal(parseU64DecimalString('9223372036854775807'), V_2P63_MINUS_1);
  assert.equal(parseU64DecimalString('9223372036854775808'), V_2P63);
  assert.equal(parseU64DecimalString('18446744073709551615'), V_MAX);
});

test('parseU64DecimalString rejects invalid strings', () => {
  const bad = [
    '', ' ', ' 1', '1 ', '\t1', '1\n', '+1', '-1', '-0',
    '01', '00', '0000123', '1.0', '0x0', '0xFFFFFFFFFFFFFFFF',
    '1_000', '1,000', 'abc', 'NaN', 'Infinity', 'null', 'undefined',
    '18446744073709551616', // overflow
  ];
  for (const s of bad) {
    expectInvalid(() => parseU64DecimalString(s));
  }
});

test('parseU64DecimalString rejects non-string input', () => {
  for (const v of [0, 1n, null, undefined, {}, []]) {
    expectInvalid(() => parseU64DecimalString(v), /string/);
  }
});

test('formatU64DecimalString formats canonical decimal strings', () => {
  assert.equal(formatU64DecimalString(0n), '0');
  assert.equal(formatU64DecimalString(1n), '1');
  assert.equal(formatU64DecimalString(V_2P63_MINUS_1), '9223372036854775807');
  assert.equal(formatU64DecimalString(V_2P63), '9223372036854775808');
  assert.equal(formatU64DecimalString(V_MAX), '18446744073709551615');
});

test('formatU64DecimalString rejects invalid values', () => {
  expectInvalid(() => formatU64DecimalString(-1n));
  expectInvalid(() => formatU64DecimalString(V_MAX + 1n));
  expectInvalid(() => formatU64DecimalString(1));
  expectInvalid(() => formatU64DecimalString('1'));
  expectInvalid(() => formatU64DecimalString(null));
  expectInvalid(() => formatU64DecimalString(undefined));
});

test('decimal parse/format round-trip', () => {
  const strings = ['0', '1', '9223372036854775807', '9223372036854775808', '18446744073709551615'];
  for (const s of strings) {
    assert.equal(formatU64DecimalString(parseU64DecimalString(s)), s);
  }
});

test('negative public input is never carrier-sanitized', () => {
  // ensure we do not accept -1n as public input (even though asUintN would map it)
  expectInvalid(() => validateU64BigInt(-1n), /negative/);
  expectInvalid(() => u64ToI64Carrier(-1n), /negative/);
  expectInvalid(() => formatU64DecimalString(-1n), /negative/);
});
