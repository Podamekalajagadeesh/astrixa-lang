'use strict';

const { inspectWasmBinary, WasmInspectError } = require('./wasm_abi_inspector.js');

const ABI_MARKER_NAME = 'astrixa.abi';
const ABI_MAGIC = [0x41, 0x58, 0x41, 0x42, 0x31]; // AXAB1
const RUNTIME_ABI_SUPPORTED = 'v0';

class AbiValidationError extends Error {
  constructor(message, details = {}) {
    super(message);
    this.name = 'AbiValidationError';
    this.code = details.code || 'invalid-abi-data';
    this.category = details.category || 'invalid-abi-data';
    this.details = details;
  }
}

function fail(message, details) {
  throw new AbiValidationError(message, details);
}

function bytesEq(a, b) {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return false;
  return true;
}

function hasNamespace(imports, ns) {
  return imports.some((imp) => imp.module === ns);
}

function parseAxab1Marker(payloadBytes, sectionIndex) {
  const p = payloadBytes instanceof Uint8Array ? payloadBytes : Uint8Array.from(payloadBytes);
  if (p.length < 12) fail('Malformed astrixa.abi marker: payload too short', { reason: 'malformed_marker', sectionIndex });
  for (let i = 0; i < ABI_MAGIC.length; i++) {
    if (p[i] !== ABI_MAGIC[i]) fail('Malformed astrixa.abi marker: bad magic', { reason: 'malformed_marker', sectionIndex });
  }
  const formatMajor = p[5];
  const formatMinor = p[6];
  const abiMajor = p[7];
  const abiMinor = p[8];
  const flags = p[9];
  const requiredCount = p[10];
  const optionalCount = p[11];
  const expectedLen = 12 + 2 * (requiredCount + optionalCount);
  if (p.length !== expectedLen) fail('Malformed astrixa.abi marker: payload length mismatch', { reason: 'malformed_marker', sectionIndex });
  if (formatMajor !== 1 || formatMinor !== 0) {
    fail(`Unsupported astrixa.abi marker format ${formatMajor}.${formatMinor}`, { reason: 'unsupported_format', formatMajor, formatMinor });
  }
  if (abiMajor !== 1) {
    fail(`Unsupported ABI major version ${abiMajor}`, { reason: 'unsupported_abi_major', abiMajor, abiMinor });
  }
  // Default reject higher minor (approved policy).
  if (abiMinor !== 0) {
    fail(`Unsupported ABI minor version ${abiMajor}.${abiMinor}`, { reason: 'unsupported_abi_minor', abiMajor, abiMinor });
  }
  // bit0 strict_known_required_only must be 1; reserved bits 1..7 must be 0
  if (flags !== 0x01) {
    fail('Malformed astrixa.abi marker: invalid flags', { reason: 'malformed_marker', flags });
  }
  const readEntries = (start, count, kind) => {
    const out = [];
    for (let i = 0; i < count; i++) {
      const off = start + i * 2;
      const id = p[off];
      const minMinor = p[off + 1];
      if (minMinor > abiMinor) {
        fail(`Malformed astrixa.abi marker: ${kind} feature ${id} min_minor exceeds abi_minor`, { reason: 'malformed_marker', id, minMinor, abiMinor });
      }
      out.push({ id, min_minor: minMinor });
    }
    return out;
  };
  const required = readEntries(12, requiredCount, 'required');
  const optional = readEntries(12 + 2 * requiredCount, optionalCount, 'optional');
  const seen = new Set();
  for (const e of [...required, ...optional]) {
    if (seen.has(e.id)) fail(`Malformed astrixa.abi marker: duplicate feature id ${e.id}`, { reason: 'malformed_marker', id: e.id });
    seen.add(e.id);
  }
  for (const r of required) {
    if (optional.some((o) => o.id === r.id)) fail(`Malformed astrixa.abi marker: feature ${r.id} overlaps required/optional`, { reason: 'malformed_marker', id: r.id });
  }
  return { formatMajor, formatMinor, abiMajor, abiMinor, flags, required, optional };
}

function featureIdList(entries) {
  return entries.map((e) => e.id);
}

function sameIdList(a, b) {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return false;
  return true;
}

function validateV1MarkerProfile(marker, imports) {
  const requiredIds = featureIdList(marker.required);
  const optionalIds = featureIdList(marker.optional);
  const knownIds = new Set([1,2,3,4,5,6,7,8]);

  for (const id of requiredIds) {
    if (!knownIds.has(id)) {
      fail(`Unsupported ABI v1 required feature ${id}`, { reason: 'unsupported_required_feature', featureId: id, abiMajor: marker.abiMajor, abiMinor: marker.abiMinor });
    }
  }
  // Unknown optional features are ignored for compatibility by policy, but they must not enable behavior.
  // Feature 7 is not claimable as supported until runtime transport exists.
  if (requiredIds.includes(7) || optionalIds.includes(7)) {
    fail('ABI v1 marker declares feature 7 (deterministic_error_categories) but runtime transport is unresolved', { reason: 'unsupported_profile', featureId: 7 });
  }

  const hasV1Imports = hasNamespace(imports, 'astrixa:v1');
  if ((requiredIds.includes(8) || optionalIds.includes(8)) && !hasV1Imports) {
    fail('ABI v1 marker declares v1 import namespace feature without astrixa:v1 imports', { reason: 'malformed_marker' });
  }
  if (hasV1Imports && !(requiredIds.includes(8) || optionalIds.includes(8))) {
    // Namespace/marker must be validated together; feature 8 required when v1 imports present.
    fail('Module uses astrixa:v1 imports but marker omits required feature 8', { reason: 'invalid_v1_import_namespace' });
  }

  // Approved initial profile only (frozen): u64_i64_slice_v1_minimal => required [1,6], optional []
  const isMinimalU64Slice = sameIdList(requiredIds, [1, 6]) && sameIdList(optionalIds, []);
  if (!isMinimalU64Slice) {
    fail('Unsupported ABI v1 marker profile for this runtime', {
      reason: 'unsupported_profile',
      required: requiredIds,
      optional: optionalIds,
      supportedProfiles: ['u64_i64_slice_v1_minimal'],
    });
  }
  if (hasV1Imports) {
    fail('Module declares astrixa:v1 imports; no v1 import namespace is supported by this runtime', { reason: 'unsupported_v1_imports' });
  }

  return { profile: 'u64_i64_slice_v1_minimal', requiredIds, optionalIds };
}

function collectNamespaces(imports) {
  return [...new Set(imports.map((i) => i.module))].sort();
}

function ensureNoUnknownNamespaces(imports) {
  const allowed = new Set(['env']);
  const namespaces = collectNamespaces(imports);
  for (const ns of namespaces) {
    if (!allowed.has(ns)) {
      if (ns === 'astrixa:v1') {
        fail('Module imports astrixa:v1 namespace without supported ABI v1 runtime profile', { reason: 'unsupported_v1_imports', namespace: ns });
      }
      fail(`Unsupported import namespace '${ns}'`, { reason: 'unsupported_import_namespace', namespace: ns });
    }
  }
}

function validateMarkerlessLegacyModule(inspection) {
  ensureNoUnknownNamespaces(inspection.imports);
  if (hasNamespace(inspection.imports, 'astrixa:v1')) {
    fail('Markerless module imports astrixa:v1 namespace', { reason: 'invalid_v1_import_namespace' });
  }
  if (inspection.hasExternalI64Carrier) {
    fail('Markerless module exposes externally visible i64 ABI carrier outside ABI v0', {
      reason: 'v1_carrier_without_marker',
      carriers: inspection.externalI64Carriers,
    });
  }
  if (inspection.hasInternalI64Type) {
    fail('Markerless module contains internal i64 type surface outside ABI v0', {
      reason: 'internal_i64_outside_v0',
      observations: inspection.internalI64Observations,
    });
  }
  return { abi: 'v0', marker: null, profile: null };
}

function validateV1MarkedModule(inspection, marker) {
  // v1 marker authorizes only declared v1 profile; legacy env imports not implicitly authorized.
  const namespaces = collectNamespaces(inspection.imports);
  for (const ns of namespaces) {
    if (ns !== 'astrixa:v1') {
      fail(`ABI v1-marked module imports unsupported namespace '${ns}' (legacy env imports are not authorized for v1-marked modules)`, {
        reason: 'unsupported_import_namespace_for_v1',
        namespace: ns,
      });
    }
  }
  const profile = validateV1MarkerProfile(marker, inspection.imports);
  // Valid marker/profile, but runtime does not implement this ABI v1 profile yet.
  fail('ABI v1 module uses u64_i64_slice_v1_minimal profile, which is not supported by this runtime', {
    reason: 'unsupported_runtime_profile',
    code: 'unsupported-abi-profile',
    category: 'runtime-error',
    abiMajor: marker.abiMajor,
    abiMinor: marker.abiMinor,
    profile: profile.profile,
    required: profile.requiredIds,
    optional: profile.optionalIds,
  });
}

function validateInspectedModule(inspection, options = {}) {
  const runtimeKind = options.runtimeKind || 'open';
  const markerSections = (inspection.customSections || []).filter((s) => s.name === ABI_MARKER_NAME);

  if (markerSections.length > 1) {
    fail('Multiple astrixa.abi marker sections are not allowed', { reason: 'malformed_marker', count: markerSections.length });
  }

  if (markerSections.length === 0) {
    // Contract runner is ABI v0-only; markerless v1 carriers are still invalid.
    const res = validateMarkerlessLegacyModule(inspection);
    if (runtimeKind === 'contract') return { ...res, runtimeKind };
    return { ...res, runtimeKind };
  }

  const marker = parseAxab1Marker(markerSections[0].payload, 0);

  // Any valid ABI v1 marker is rejected by v0-only runtimes/profiles today.
  if (runtimeKind === 'contract') {
    // Contract runner explicitly ABI v0-only.
    // Still validate marker shape/profile classification for clear error.
    const namespaces = collectNamespaces(inspection.imports);
    for (const ns of namespaces) {
      if (ns !== 'astrixa:v1' && ns !== 'env') {
        fail(`Unsupported import namespace '${ns}'`, { reason: 'unsupported_import_namespace', namespace: ns });
      }
    }
    // If marker is otherwise valid, reject as ABI v1 unsupported for contract runner.
    validateV1MarkerProfile(marker, inspection.imports);
    fail('ABI v1 modules are not supported by the contract runner (ABI v0-only)', {
      reason: 'contract_runner_v1_unsupported',
      code: 'unsupported-abi-version',
      category: 'runtime-error',
      abiMajor: marker.abiMajor,
      abiMinor: marker.abiMinor,
    });
  }

  return validateV1MarkedModule(inspection, marker);
}

function validateWasmBytes(bytes, options = {}) {
  let inspection;
  try {
    inspection = inspectWasmBinary(bytes);
  } catch (e) {
    if (e instanceof WasmInspectError || e?.name === 'WasmInspectError') {
      fail(`Invalid WASM module: ${e.message}`, { reason: 'invalid_wasm', cause: e.message });
    }
    fail(`Invalid WASM module: ${e && e.message ? e.message : String(e)}`, { reason: 'invalid_wasm' });
  }
  return validateInspectedModule(inspection, options);
}

module.exports = {
  validateWasmBytes,
  validateInspectedModule,
  parseAxab1Marker,
  AbiValidationError,
  RUNTIME_ABI_SUPPORTED,
};
