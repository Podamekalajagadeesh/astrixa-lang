'use strict';

/**
 * ABI v1 U64 boundary helpers (DESIGN-SPEC IMPLEMENTATION SUPPORT ONLY).
 *
 * This module is isolated and reusable. It is NOT wired into runtime entry points
 * and does NOT enable ABI v1 execution. ABI v0 behavior is unchanged.
 *
 * Spec: spec/abi-v1-u64-boundary.md
 *
 * Domains (must not be conflated):
 * - Public U64: unsigned integer BigInt in [0n, 2^64-1].
 * - WASM i64 carrier: signed two's-complement 64-bit BigInt bit-pattern view.
 */

const U64_MIN = 0n;
const U64_MAX = 0xFFFF_FFFF_FFFF_FFFFn; // 2^64 - 1

class U64BoundaryError extends TypeError {
  constructor(message, details = {}) {
    super(message);
    this.name = 'U64BoundaryError';
    this.code = details.code || 'invalid-abi-data';
    this.category = details.category || 'invalid-abi-data';
    this.details = details;
  }
}

function invalid(message, details) {
  throw new U64BoundaryError(message, { code: 'invalid-abi-data', category: 'invalid-abi-data', ...details });
}

function isCanonicalUnsignedDecimalString(s) {
  return typeof s === 'string' && /^(?:0|[1-9][0-9]*)$/.test(s);
}

/**
 * Validate a public U64 value supplied as a JS BigInt.
 * Rejects JS Number, non-BigInt, negative, and overflow (> 2^64-1).
 * Returns the validated BigInt.
 */
function validateU64BigInt(value, name = 'u64') {
  if (typeof value !== 'bigint') {
    invalid(`${name} must be a BigInt (JS Number is not allowed)`, { reason: 'type', gotType: typeof value });
  }
  if (value < U64_MIN) {
    invalid(`${name} must not be negative`, { reason: 'negative' });
  }
  if (value > U64_MAX) {
    invalid(`${name} exceeds U64 max (2^64-1)`, { reason: 'overflow' });
  }
  return value;
}

/**
 * Convert a validated public U64 BigInt to a WASM i64 carrier BigInt.
 * Uses BigInt.asIntN(64, value) after strict validation.
 * Values >= 2^63 become negative signed-i64 BigInt carriers (same bit pattern).
 */
function u64ToI64Carrier(value, name = 'u64') {
  const u = validateU64BigInt(value, name);
  return BigInt.asIntN(64, u);
}

/**
 * Normalize a WASM i64 carrier BigInt back to a public unsigned U64 BigInt.
 * Uses BigInt.asUintN(64, carrier). Accepts any BigInt i64 carrier (including
 * negative signed carriers returned by WASM). Rejects non-BigInt.
 */
function i64CarrierToU64(carrier, name = 'i64Carrier') {
  if (typeof carrier !== 'bigint') {
    invalid(`${name} must be a BigInt`, { reason: 'type', gotType: typeof carrier });
  }
  // No range rejection: any 64-bit signed carrier is a valid bit pattern.
  // asUintN normalizes to the unsigned U64 domain.
  return BigInt.asUintN(64, carrier);
}

/**
 * Parse a canonical unsigned decimal string into a public U64 BigInt.
 * Accepts only "0" or [1-9][0-9]* (no sign, no leading zeros, no whitespace, no junk).
 */
function parseU64DecimalString(text, name = 'u64') {
  if (typeof text !== 'string') {
    invalid(`${name} decimal input must be a string`, { reason: 'type', gotType: typeof text });
  }
  if (!isCanonicalUnsignedDecimalString(text)) {
    invalid(`${name} is not a canonical unsigned decimal string`, { reason: 'format' });
  }
  const value = BigInt(text); // safe: format already validated
  if (value > U64_MAX) {
    invalid(`${name} exceeds U64 max (2^64-1)`, { reason: 'overflow' });
  }
  return value;
}

/**
 * Format a public U64 BigInt as a canonical unsigned decimal string.
 * Validates the value first.
 */
function formatU64DecimalString(value, name = 'u64') {
  const u = validateU64BigInt(value, name);
  return u.toString(10);
}

module.exports = {
  U64_MIN,
  U64_MAX,
  U64BoundaryError,
  isCanonicalUnsignedDecimalString,
  validateU64BigInt,
  u64ToI64Carrier,
  i64CarrierToU64,
  parseU64DecimalString,
  formatU64DecimalString,
};
