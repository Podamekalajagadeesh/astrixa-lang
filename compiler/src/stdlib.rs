//! ASTRIXA Standard Library Registry
//!
//! This module defines all built-in functions available in ASTRIXA.
//! These functions are provided by the runtime and compiled as WASM imports.
//!
//! Design principles:
//! - Minimal: Only essential functions
//! - Fast: Zero overhead (direct WASM imports)
//! - Explicit: Clear function names and purposes
//! - Web3-ready: Includes crypto functions for blockchain
//! - WASM-friendly: All signatures compatible with WASM types

/// Standard library function category
#[derive(Debug, Clone, PartialEq)]
pub enum StdlibCategory {
    Core,       // Essential I/O: print, input, len, exit
    Math,       // Math operations: abs, pow, sqrt, rand
    Time,       // Time functions: time, sleep
    Crypto,     // Web3 crypto: hash, keccak, sha256
    String,     // String operations: len, concat, substr
    FileSystem, // File operations: fs.read, fs.write, fs.delete
    AI,         // STEP 52: AI-native functions: generate, embed, classify
    Web3,       // STEP 53: Web3-native functions: wallet, sign, balance, send
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbiValueKind {
    Int,
    String,
    Bool,
    Void,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WasmVal {
    I32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WasmImportDecl {
    pub module: &'static str,
    pub name: &'static str,
    pub wasm_func_name: &'static str,
    pub params: &'static [WasmVal],
    pub results: &'static [WasmVal],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedImport {
    pub import: WasmImportDecl,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VariantImportMapping {
    pub selector: MappingSelector,
    pub variants: &'static [ImportVariant],
    pub default_variant_symbol: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImportVariant {
    pub symbol: &'static str,
    pub when: VariantWhen,
    pub import: WasmImportDecl,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MappingSelector {
    /// Existing lowering decision for print/println (infer arg0 type).
    Arg0TypeTextOrInt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariantWhen {
    Arg0TextLike,
    Arg0IntOrBool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WasmImportMapping {
    Fixed(FixedImport),
    Variants(VariantImportMapping),
    /// No direct host import emitted by current lowering/codegen path.
    NoDirectImport(NoDirectImportReason),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoDirectImportReason {
    LoweredToControlFlowAndPanic,
    InternalWasmHelper,
    ReservedUnmapped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceCallability {
    Callable,
    CompileTimeRejected { reason: &'static str },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceArgSpec {
    pub kind: Option<ArgKind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapabilityMode {
    None,
    Required,
    RequiredForLiveModeOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeProfile {
    AppOpen,
    SecureApp,
    ContractRunner,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileCapability {
    pub profile: RuntimeProfile,
    pub mode: CapabilityMode,
    pub capability: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeterminismClass {
    Deterministic,
    Nondeterministic,
    ModeDependent,
    HostEffect,
    ApproximateAlgorithm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupportStatus {
    Supported,
    LegacyCompatible,
    Stub,
    Unsupported,
    Inconsistent,
    ApproximateUnsafe,
    Experimental,
    Unresolved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceBuiltinAbi {
    /// Declared source-level arg specs for the primary signature (indexed by
    /// source arg position). This is NOT a complete accepted-call-form model.
    ///
    /// Variable-arity source builtins (behavior preserved; enforced by
    /// typechecker/lowering, not by this field):
    /// - `require`: accepts 1 or 2 arguments (condition[, message]).
    /// - `revert`: accepts 0 or 1 argument ([message]).
    /// - `assert`: accepts 1 argument (condition).
    ///
    /// Do not present a primary signature as the complete ABI/call-form surface.
    pub args: &'static [SourceArgSpec],
    pub callability: SourceCallability,
    pub wasm_mapping: WasmImportMapping,
    pub capability: &'static [ProfileCapability],
    pub determinism: DeterminismClass,
    pub support: SupportStatus,
}

/// Standard library function signature
#[derive(Debug, Clone)]
pub struct StdlibFunction {
    pub name: &'static str,
    pub category: StdlibCategory,
    pub description: &'static str,
    /// Arguments as written in source, which is not the number of machine
    /// parameters the import is declared with.
    ///
    /// A builtin's import can be declared with more parameters than the call
    /// site has arguments: `web3.sign` is imported with two machine parameters
    /// and called with one. Counting those would demand four arguments at the
    /// call site and reject every correct call, so this is the source-level
    /// count and nothing else.
    pub param_count: usize,
    pub return_type: &'static str,
    /// Canonical ABI metadata (source-level). Must remain consistent with the
    /// legacy fields above; tests enforce parity.
    pub abi: SourceBuiltinAbi,
}

/// Every registered builtin's name, qualified where it is qualified.
///
/// The registry is public and its entries are, so this is a convenience rather
/// than a necessity — but "what functions does this language have?" is a question
/// with more than one caller: the compiler tests check the VS Code grammar's
/// builtin list against it, and `astrixa templates` could print it. Reaching into
/// `STDLIB_FUNCTIONS` directly from a test is fine until it is needed in two
/// places.
pub fn all_names() -> impl Iterator<Item = &'static str> {
    STDLIB_FUNCTIONS.iter().map(|f| f.name)
}

/// The declared arity of a builtin, in source-level arguments.
///
/// `None` for a name that is not a registered builtin. The type checker uses this
/// to reject a call with the wrong number of arguments; see [`StdlibFunction`]
/// for why the count is not the import's machine parameter count.
pub fn builtin_arity(name: &str) -> Option<usize> {
    get_stdlib_info(name).map(|f| f.param_count)
}

/// What a builtin accepts at one argument position.
///
/// `STDLIB_FUNCTIONS` records how many arguments a builtin takes and what it
/// returns, and nothing about what it accepts — so this is the other half, for
/// the positions where the answer is unambiguous. It sits beside
/// [`is_string_param_builtin`] rather than inside it: those three walk `print`,
/// `println` and `panic`, which accept a *choice* of types because lowering picks
/// the host import from the argument's type, while these accept one kind.
///
/// A builtin whose argument type is genuinely open is absent rather than guessed
/// at, because a guessed check is a way to reject correct programs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgKind {
    Int,
    Text,
    /// `len`: text is counted to its NUL terminator, an array is read at its
    /// length word. Nothing else has a length this builtin can read.
    TextOrArray,
}

// -----------------------------------------------------------------------------
// ABI v1 metadata scaffolding (FROZEN DESIGN BASELINE: spec/host-abi-v1-design.md)
// -----------------------------------------------------------------------------
// Additive-only metadata types. These DO NOT drive codegen, lowering, typechecking,
// runtime behavior, or source builtin reachability. ABI v0 remains authoritative
// for existing behavior.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbiVersionId {
    V0,
    V1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbiSpecMaturity {
    ObservedLegacy,
    DesignFrozen,
    MetadataScaffolded,
    PartiallyImplemented,
    Implemented,
    Deprecated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbiFeatureSupport {
    Unsupported,
    Deferred,
    MetadataScaffolded,
    Implemented,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbiV1Feature {
    CustomSectionAstrixaAbi,
    ImportNamespaceAstrixV1,
    I64Carrier,
    PtrLenCarrier,
    FixedByteObjects,
    LengthPrefixedBytes,
    CanonicalU256BigEndianObject,
    ExplicitNoImplicitNarrowing,
    DeterministicErrorCategories,
    StableVersionNegotiation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbiV1FeatureDecl {
    pub feature: AbiV1Feature,
    pub support: AbiFeatureSupport,
    pub required: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbiV1NegotiationRule {
    RequireCustomSectionMarker,
    RequireVersionedImportNamespaceForV1,
    RejectUnsupportedVersion,
    RejectMissingOrAmbiguousMarkerWhenRequired,
    RejectMixedIncompatibleV0V1,
    NoSilentFallback,
    CompatibilityShimOnlyWhenExplicitlyDeclared,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbiV1VersionDecl {
    pub version: AbiVersionId,
    pub major: u16,
    pub minor: u16,
    pub maturity: AbiSpecMaturity,
    pub custom_section: &'static str,
    pub import_namespace: &'static str,
    pub features: &'static [AbiV1FeatureDecl],
    pub negotiation_rules: &'static [AbiV1NegotiationRule],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbiPhysicalWasmType {
    I32,
    I64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbiLogicalCarrier {
    ScalarI32,
    ScalarI64,
    PtrI32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbiParamLayout {
    /// One physical WASM parameter.
    Scalar(AbiPhysicalWasmType),
    /// Two physical WASM parameters: pointer i32, length i32. Not one value.
    PtrLenI32I32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbiReturnLayout {
    /// Single WASM return value only (MVP ABI v1).
    ScalarI32,
    ScalarI64,
    PtrI32,
}

impl AbiParamLayout {
    pub const fn wasm_types(&self) -> &'static [AbiPhysicalWasmType] {
        match self {
            AbiParamLayout::Scalar(AbiPhysicalWasmType::I32) => &[AbiPhysicalWasmType::I32],
            AbiParamLayout::Scalar(AbiPhysicalWasmType::I64) => &[AbiPhysicalWasmType::I64],
            AbiParamLayout::PtrLenI32I32 => &[AbiPhysicalWasmType::I32, AbiPhysicalWasmType::I32],
        }
    }
}

impl AbiReturnLayout {
    pub const fn wasm_type(&self) -> AbiPhysicalWasmType {
        match self {
            AbiReturnLayout::ScalarI32 | AbiReturnLayout::PtrI32 => AbiPhysicalWasmType::I32,
            AbiReturnLayout::ScalarI64 => AbiPhysicalWasmType::I64,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbiV1LanguageType {
    Int,
    Bool,
    U64,
    U256,
    Address,
    Bytes32,
    Bytes,
    StringV0Legacy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbiV1PointerTarget {
    None,
    ObjectHeader,
    PayloadData,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbiV1MemoryRepresentation {
    NoneScalar,
    FixedByteObject {
        size_bytes: u32,
        min_alignment_bytes: u32,
    },
    LengthPrefixedBytes {
        len_header_bytes: u32,
        len_header_type: AbiPhysicalWasmType,
        min_alignment_bytes: u32,
        data_follows_header: bool,
        pointer_targets_header: bool,
    },
    V0NullTerminatedString,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbiV1ExternalEncoding {
    I32Signed,
    I64UnsignedDecimalOrExplicitHex,
    U256FixedWidth32ByteBigEndianHex64Lower,
    EthereumRpcQuantityHexAdapterOnly,
    AddressHex40Lower,
    Bytes32Hex64Lower,
    BytesRawOrHexOrBase64ApiDeclared,
    StringUtf8V0NullTerminated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbiV1ByteOrder {
    NotApplicable,
    BigEndian,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbiV1Ownership {
    ValueCopy,
    BorrowedReadOnly,
    CalleeAllocatedReturn,
    CallerProvidedOutParam,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbiV1ValidationRule {
    I32Range,
    Bool01,
    U64Range,
    FixedLength20,
    FixedLength32,
    BytesLenNonNegativeI32,
    BytesBoundsOverflowSafe,
    PointerNonNullNonZero,
    PointerWithinLinearMemory,
    BoundsValidatedBeforeAccess,
    Utf8RequiredForStringConversion,
    NoImplicitNarrowingTruncationReinterpretation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbiV1TypeDesc {
    pub language_type: AbiV1LanguageType,
    pub logical_carrier: AbiLogicalCarrier,
    pub memory: AbiV1MemoryRepresentation,
    pub external_encoding: AbiV1ExternalEncoding,
    pub canonical_memory_byte_order: AbiV1ByteOrder,
    pub validations: &'static [AbiV1ValidationRule],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbiV1Param {
    pub type_desc: AbiV1TypeDesc,
    pub layout: AbiParamLayout,
    pub ownership: AbiV1Ownership,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbiV1Return {
    pub type_desc: AbiV1TypeDesc,
    pub layout: AbiReturnLayout,
    pub ownership: AbiV1Ownership,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbiV1ErrorCategory {
    WasmTrap,
    CompileError,
    RuntimeError,
    CapabilityDenied,
    InvalidAbiData,
    InvalidConversion,
    AllocationFailure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbiV1SymbolKind {
    DesignExample,
    SpecDeclaredFunction,
    SourceBuiltin,
    CodegenImport,
    RuntimeHostFunction,
    InternalHelper,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbiV1Availability {
    DeclaredNotImplemented,
    MetadataScaffoldedOnly,
    ImplementedUnavailable,
    ImplementedSourceCallable,
    ImplementedProfileGated,
    DesignExampleOnly,
    /// Compiler-recognized ABI v1 intrinsic: valid compile-time constants are folded;
    /// non-constant/runtime execution remains blocked (e.g. unspecified error transport).
    PartiallyImplementedConstFoldOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbiV1FunctionSig {
    /// Metadata-only signature. Not a source builtin, not an import, not codegen-wired.
    pub name: &'static str,
    pub symbol_kind: AbiV1SymbolKind,
    pub version: AbiVersionId,
    pub maturity: AbiSpecMaturity,
    pub params: &'static [AbiV1Param],
    pub returns: &'static [AbiV1Return],
    pub returns_single_value: bool,
    pub capability: &'static [ProfileCapability],
    pub determinism: DeterminismClass,
    pub source_reachable: bool,
    pub availability: AbiV1Availability,
    pub notes: &'static str,
}

pub const ABI_V1_VERSION_DECL: AbiV1VersionDecl = AbiV1VersionDecl {
    version: AbiVersionId::V1,
    major: 1,
    minor: 0,
    maturity: AbiSpecMaturity::MetadataScaffolded,
    custom_section: "astrixa.abi",
    import_namespace: "astrixa:v1",
    features: &[
        AbiV1FeatureDecl {
            feature: AbiV1Feature::CustomSectionAstrixaAbi,
            support: AbiFeatureSupport::MetadataScaffolded,
            required: true,
        },
        AbiV1FeatureDecl {
            feature: AbiV1Feature::ImportNamespaceAstrixV1,
            support: AbiFeatureSupport::MetadataScaffolded,
            required: true,
        },
        AbiV1FeatureDecl {
            feature: AbiV1Feature::I64Carrier,
            support: AbiFeatureSupport::MetadataScaffolded,
            required: true,
        },
        AbiV1FeatureDecl {
            feature: AbiV1Feature::PtrLenCarrier,
            support: AbiFeatureSupport::MetadataScaffolded,
            required: true,
        },
        AbiV1FeatureDecl {
            feature: AbiV1Feature::FixedByteObjects,
            support: AbiFeatureSupport::MetadataScaffolded,
            required: true,
        },
        AbiV1FeatureDecl {
            feature: AbiV1Feature::LengthPrefixedBytes,
            support: AbiFeatureSupport::MetadataScaffolded,
            required: true,
        },
        AbiV1FeatureDecl {
            feature: AbiV1Feature::CanonicalU256BigEndianObject,
            support: AbiFeatureSupport::MetadataScaffolded,
            required: true,
        },
        AbiV1FeatureDecl {
            feature: AbiV1Feature::ExplicitNoImplicitNarrowing,
            support: AbiFeatureSupport::MetadataScaffolded,
            required: true,
        },
        AbiV1FeatureDecl {
            feature: AbiV1Feature::DeterministicErrorCategories,
            support: AbiFeatureSupport::MetadataScaffolded,
            required: true,
        },
        AbiV1FeatureDecl {
            feature: AbiV1Feature::StableVersionNegotiation,
            support: AbiFeatureSupport::Deferred,
            required: true,
        },
    ],
    negotiation_rules: &[
        AbiV1NegotiationRule::RequireCustomSectionMarker,
        AbiV1NegotiationRule::RequireVersionedImportNamespaceForV1,
        AbiV1NegotiationRule::RejectUnsupportedVersion,
        AbiV1NegotiationRule::RejectMissingOrAmbiguousMarkerWhenRequired,
        AbiV1NegotiationRule::RejectMixedIncompatibleV0V1,
        AbiV1NegotiationRule::NoSilentFallback,
        AbiV1NegotiationRule::CompatibilityShimOnlyWhenExplicitlyDeclared,
    ],
};

pub const ABI_V1_TYPE_INT: AbiV1TypeDesc = AbiV1TypeDesc {
    language_type: AbiV1LanguageType::Int,
    logical_carrier: AbiLogicalCarrier::ScalarI32,
    memory: AbiV1MemoryRepresentation::NoneScalar,
    external_encoding: AbiV1ExternalEncoding::I32Signed,
    canonical_memory_byte_order: AbiV1ByteOrder::NotApplicable,
    validations: &[
        AbiV1ValidationRule::I32Range,
        AbiV1ValidationRule::NoImplicitNarrowingTruncationReinterpretation,
    ],
};
pub const ABI_V1_TYPE_BOOL: AbiV1TypeDesc = AbiV1TypeDesc {
    language_type: AbiV1LanguageType::Bool,
    logical_carrier: AbiLogicalCarrier::ScalarI32,
    memory: AbiV1MemoryRepresentation::NoneScalar,
    external_encoding: AbiV1ExternalEncoding::I32Signed,
    canonical_memory_byte_order: AbiV1ByteOrder::NotApplicable,
    validations: &[AbiV1ValidationRule::Bool01],
};
pub const ABI_V1_TYPE_U64: AbiV1TypeDesc = AbiV1TypeDesc {
    language_type: AbiV1LanguageType::U64,
    logical_carrier: AbiLogicalCarrier::ScalarI64,
    memory: AbiV1MemoryRepresentation::NoneScalar,
    external_encoding: AbiV1ExternalEncoding::I64UnsignedDecimalOrExplicitHex,
    canonical_memory_byte_order: AbiV1ByteOrder::NotApplicable,
    validations: &[
        AbiV1ValidationRule::U64Range,
        AbiV1ValidationRule::NoImplicitNarrowingTruncationReinterpretation,
    ],
};
pub const ABI_V1_TYPE_U256: AbiV1TypeDesc = AbiV1TypeDesc {
    language_type: AbiV1LanguageType::U256,
    logical_carrier: AbiLogicalCarrier::PtrI32,
    memory: AbiV1MemoryRepresentation::FixedByteObject {
        size_bytes: 32,
        min_alignment_bytes: 4,
    },
    external_encoding: AbiV1ExternalEncoding::U256FixedWidth32ByteBigEndianHex64Lower,
    canonical_memory_byte_order: AbiV1ByteOrder::BigEndian,
    validations: &[
        AbiV1ValidationRule::FixedLength32,
        AbiV1ValidationRule::PointerNonNullNonZero,
        AbiV1ValidationRule::PointerWithinLinearMemory,
        AbiV1ValidationRule::BoundsValidatedBeforeAccess,
        AbiV1ValidationRule::NoImplicitNarrowingTruncationReinterpretation,
    ],
};
pub const ABI_V1_TYPE_ADDRESS: AbiV1TypeDesc = AbiV1TypeDesc {
    language_type: AbiV1LanguageType::Address,
    logical_carrier: AbiLogicalCarrier::PtrI32,
    memory: AbiV1MemoryRepresentation::FixedByteObject {
        size_bytes: 20,
        min_alignment_bytes: 4,
    },
    external_encoding: AbiV1ExternalEncoding::AddressHex40Lower,
    canonical_memory_byte_order: AbiV1ByteOrder::NotApplicable,
    validations: &[
        AbiV1ValidationRule::FixedLength20,
        AbiV1ValidationRule::PointerNonNullNonZero,
        AbiV1ValidationRule::PointerWithinLinearMemory,
        AbiV1ValidationRule::BoundsValidatedBeforeAccess,
        AbiV1ValidationRule::NoImplicitNarrowingTruncationReinterpretation,
    ],
};
pub const ABI_V1_TYPE_BYTES32: AbiV1TypeDesc = AbiV1TypeDesc {
    language_type: AbiV1LanguageType::Bytes32,
    logical_carrier: AbiLogicalCarrier::PtrI32,
    memory: AbiV1MemoryRepresentation::FixedByteObject {
        size_bytes: 32,
        min_alignment_bytes: 4,
    },
    external_encoding: AbiV1ExternalEncoding::Bytes32Hex64Lower,
    canonical_memory_byte_order: AbiV1ByteOrder::NotApplicable,
    validations: &[
        AbiV1ValidationRule::FixedLength32,
        AbiV1ValidationRule::PointerNonNullNonZero,
        AbiV1ValidationRule::PointerWithinLinearMemory,
        AbiV1ValidationRule::BoundsValidatedBeforeAccess,
        AbiV1ValidationRule::NoImplicitNarrowingTruncationReinterpretation,
    ],
};
pub const ABI_V1_TYPE_BYTES: AbiV1TypeDesc = AbiV1TypeDesc {
    language_type: AbiV1LanguageType::Bytes,
    logical_carrier: AbiLogicalCarrier::PtrI32,
    memory: AbiV1MemoryRepresentation::LengthPrefixedBytes {
        len_header_bytes: 4,
        len_header_type: AbiPhysicalWasmType::I32,
        min_alignment_bytes: 4,
        data_follows_header: true,
        pointer_targets_header: true,
    },
    external_encoding: AbiV1ExternalEncoding::BytesRawOrHexOrBase64ApiDeclared,
    canonical_memory_byte_order: AbiV1ByteOrder::NotApplicable,
    validations: &[
        AbiV1ValidationRule::BytesLenNonNegativeI32,
        AbiV1ValidationRule::BytesBoundsOverflowSafe,
        AbiV1ValidationRule::PointerNonNullNonZero,
        AbiV1ValidationRule::PointerWithinLinearMemory,
        AbiV1ValidationRule::BoundsValidatedBeforeAccess,
    ],
};
pub const ABI_V1_TYPE_STRING_V0: AbiV1TypeDesc = AbiV1TypeDesc {
    language_type: AbiV1LanguageType::StringV0Legacy,
    logical_carrier: AbiLogicalCarrier::PtrI32,
    memory: AbiV1MemoryRepresentation::V0NullTerminatedString,
    external_encoding: AbiV1ExternalEncoding::StringUtf8V0NullTerminated,
    canonical_memory_byte_order: AbiV1ByteOrder::NotApplicable,
    validations: &[
        AbiV1ValidationRule::PointerNonNullNonZero,
        AbiV1ValidationRule::PointerWithinLinearMemory,
        AbiV1ValidationRule::BoundsValidatedBeforeAccess,
    ],
};

pub const ABI_V1_PARAM_INT: AbiV1Param = AbiV1Param {
    type_desc: ABI_V1_TYPE_INT,
    layout: AbiParamLayout::Scalar(AbiPhysicalWasmType::I32),
    ownership: AbiV1Ownership::ValueCopy,
};
pub const ABI_V1_PARAM_BOOL: AbiV1Param = AbiV1Param {
    type_desc: ABI_V1_TYPE_BOOL,
    layout: AbiParamLayout::Scalar(AbiPhysicalWasmType::I32),
    ownership: AbiV1Ownership::ValueCopy,
};
pub const ABI_V1_PARAM_U64: AbiV1Param = AbiV1Param {
    type_desc: ABI_V1_TYPE_U64,
    layout: AbiParamLayout::Scalar(AbiPhysicalWasmType::I64),
    ownership: AbiV1Ownership::ValueCopy,
};
pub const ABI_V1_PARAM_U256: AbiV1Param = AbiV1Param {
    type_desc: ABI_V1_TYPE_U256,
    layout: AbiParamLayout::Scalar(AbiPhysicalWasmType::I32),
    ownership: AbiV1Ownership::BorrowedReadOnly,
};
pub const ABI_V1_PARAM_ADDRESS: AbiV1Param = AbiV1Param {
    type_desc: ABI_V1_TYPE_ADDRESS,
    layout: AbiParamLayout::Scalar(AbiPhysicalWasmType::I32),
    ownership: AbiV1Ownership::BorrowedReadOnly,
};
pub const ABI_V1_PARAM_BYTES32: AbiV1Param = AbiV1Param {
    type_desc: ABI_V1_TYPE_BYTES32,
    layout: AbiParamLayout::Scalar(AbiPhysicalWasmType::I32),
    ownership: AbiV1Ownership::BorrowedReadOnly,
};
pub const ABI_V1_PARAM_BYTES: AbiV1Param = AbiV1Param {
    type_desc: ABI_V1_TYPE_BYTES,
    layout: AbiParamLayout::PtrLenI32I32,
    ownership: AbiV1Ownership::BorrowedReadOnly,
};
pub const ABI_V1_PARAM_STRING_V0: AbiV1Param = AbiV1Param {
    type_desc: ABI_V1_TYPE_STRING_V0,
    layout: AbiParamLayout::Scalar(AbiPhysicalWasmType::I32),
    ownership: AbiV1Ownership::BorrowedReadOnly,
};

pub const ABI_V1_RET_INT: AbiV1Return = AbiV1Return {
    type_desc: ABI_V1_TYPE_INT,
    layout: AbiReturnLayout::ScalarI32,
    ownership: AbiV1Ownership::ValueCopy,
};
pub const ABI_V1_RET_BOOL: AbiV1Return = AbiV1Return {
    type_desc: ABI_V1_TYPE_BOOL,
    layout: AbiReturnLayout::ScalarI32,
    ownership: AbiV1Ownership::ValueCopy,
};
pub const ABI_V1_RET_U64: AbiV1Return = AbiV1Return {
    type_desc: ABI_V1_TYPE_U64,
    layout: AbiReturnLayout::ScalarI64,
    ownership: AbiV1Ownership::ValueCopy,
};
pub const ABI_V1_RET_U256: AbiV1Return = AbiV1Return {
    type_desc: ABI_V1_TYPE_U256,
    layout: AbiReturnLayout::PtrI32,
    ownership: AbiV1Ownership::CalleeAllocatedReturn,
};
pub const ABI_V1_RET_ADDRESS: AbiV1Return = AbiV1Return {
    type_desc: ABI_V1_TYPE_ADDRESS,
    layout: AbiReturnLayout::PtrI32,
    ownership: AbiV1Ownership::CalleeAllocatedReturn,
};
pub const ABI_V1_RET_BYTES32: AbiV1Return = AbiV1Return {
    type_desc: ABI_V1_TYPE_BYTES32,
    layout: AbiReturnLayout::PtrI32,
    ownership: AbiV1Ownership::CalleeAllocatedReturn,
};
pub const ABI_V1_RET_BYTES: AbiV1Return = AbiV1Return {
    type_desc: ABI_V1_TYPE_BYTES,
    layout: AbiReturnLayout::PtrI32,
    ownership: AbiV1Ownership::CalleeAllocatedReturn,
};
pub const ABI_V1_RET_STRING_V0: AbiV1Return = AbiV1Return {
    type_desc: ABI_V1_TYPE_STRING_V0,
    layout: AbiReturnLayout::PtrI32,
    ownership: AbiV1Ownership::CalleeAllocatedReturn,
};

/// Metadata-only sample signatures. NOT source builtins, NOT imports, NOT reachable.
pub const ABI_V1_SAMPLE_SIGNATURES: &[AbiV1FunctionSig] = &[
    AbiV1FunctionSig {
        name: "abi_v1.sample.identity_u64",
        symbol_kind: AbiV1SymbolKind::DesignExample,
        version: AbiVersionId::V1,
        maturity: AbiSpecMaturity::MetadataScaffolded,
        params: &[ABI_V1_PARAM_U64],
        returns: &[ABI_V1_RET_U64],
        returns_single_value: true,
        capability: &[],
        determinism: DeterminismClass::Deterministic,
        source_reachable: false,
        availability: AbiV1Availability::DesignExampleOnly,
        notes: "Scaffolding example only; no codegen/runtime wiring.",
    },
    AbiV1FunctionSig {
        name: "abi_v1.sample.echo_u256",
        symbol_kind: AbiV1SymbolKind::DesignExample,
        version: AbiVersionId::V1,
        maturity: AbiSpecMaturity::MetadataScaffolded,
        params: &[ABI_V1_PARAM_U256],
        returns: &[ABI_V1_RET_U256],
        returns_single_value: true,
        capability: &[],
        determinism: DeterminismClass::Deterministic,
        source_reachable: false,
        availability: AbiV1Availability::DesignExampleOnly,
        notes:
            "U256 canonical 32-byte big-endian object; limbs are internal-only and not represented.",
    },
    AbiV1FunctionSig {
        name: "abi_v1.sample.bytes_len",
        symbol_kind: AbiV1SymbolKind::DesignExample,
        version: AbiVersionId::V1,
        maturity: AbiSpecMaturity::MetadataScaffolded,
        params: &[ABI_V1_PARAM_BYTES],
        returns: &[ABI_V1_RET_INT],
        returns_single_value: true,
        capability: &[],
        determinism: DeterminismClass::Deterministic,
        source_reachable: false,
        availability: AbiV1Availability::DesignExampleOnly,
        notes: "Bytes arg uses ptr_len [i32,i32]; return is single i32 scalar.",
    },
    AbiV1FunctionSig {
        name: "abi_v1.sample.return_bytes",
        symbol_kind: AbiV1SymbolKind::DesignExample,
        version: AbiVersionId::V1,
        maturity: AbiSpecMaturity::MetadataScaffolded,
        params: &[ABI_V1_PARAM_BYTES],
        returns: &[ABI_V1_RET_BYTES],
        returns_single_value: true,
        capability: &[],
        determinism: DeterminismClass::Deterministic,
        source_reachable: false,
        availability: AbiV1Availability::DesignExampleOnly,
        notes: "Returned Bytes is single i32 ptr to length-prefixed object (len:i32,data[len]).",
    },
];

/// ABI v1 checked conversion signatures (compiler intrinsics, NOT host imports).
/// Frozen semantics (design): checked explicit conversions only; invalid conversion
/// maps to AbiV1ErrorCategory::InvalidConversion; no implicit Int/U64 conversion.
/// NOT ABI v0 source builtins, NOT host/WASM imports, NOT in STDLIB_FUNCTIONS/KNOWN_CODEGEN_IMPORTS.
/// Compiler-recognized as explicit ABI v1 source-level intrinsics: valid compile-time constants
/// are typechecked and folded/lowered to constants. Non-constant runtime execution is unavailable
/// (InvalidConversion runtime transport unspecified).
pub const ABI_V1_CONVERSION_SIGNATURES: &[AbiV1FunctionSig] = &[
    AbiV1FunctionSig {
        name: "int_to_u64",
        symbol_kind: AbiV1SymbolKind::SpecDeclaredFunction,
        version: AbiVersionId::V1,
        maturity: AbiSpecMaturity::PartiallyImplemented,
        params: &[ABI_V1_PARAM_INT],
        returns: &[ABI_V1_RET_U64],
        returns_single_value: true,
        capability: &[],
        determinism: DeterminismClass::Deterministic,
        source_reachable: true, // compiler-recognized ABI v1 intrinsic (not a v0 stdlib builtin / not a host import)
        availability: AbiV1Availability::PartiallyImplementedConstFoldOnly,
        notes: "ABI v1 checked conversion intrinsic. Compiler-recognized under explicit ABI v1 only (not ABI v0 builtin, not host/WASM import). Valid compile-time Int constants 0..=2147483647 are folded to U64 constants; invalid constants rejected diagnostically. Non-constant runtime execution not implemented: InvalidConversion transport unspecified.",
    },
    AbiV1FunctionSig {
        name: "u64_to_int",
        symbol_kind: AbiV1SymbolKind::SpecDeclaredFunction,
        version: AbiVersionId::V1,
        maturity: AbiSpecMaturity::PartiallyImplemented,
        params: &[ABI_V1_PARAM_U64],
        returns: &[ABI_V1_RET_INT],
        returns_single_value: true,
        capability: &[],
        determinism: DeterminismClass::Deterministic,
        source_reachable: true, // compiler-recognized ABI v1 intrinsic (not a v0 stdlib builtin / not a host import)
        availability: AbiV1Availability::PartiallyImplementedConstFoldOnly,
        notes: "ABI v1 checked conversion intrinsic. Compiler-recognized under explicit ABI v1 only (not ABI v0 builtin, not host/WASM import). Valid compile-time U64 constants 0..=2147483647 are folded to Int constants; invalid constants rejected diagnostically. Non-constant runtime execution not implemented: InvalidConversion transport unspecified.",
    },
];

impl ArgKind {
    /// How this kind reads in a diagnostic.
    pub fn describe(self) -> &'static str {
        match self {
            ArgKind::Int => "an integer",
            ArgKind::Text => "text",
            ArgKind::TextOrArray => "text, bytes, or an array",
        }
    }

    /// Whether a value of `ty` may be passed for this kind.
    ///
    /// `Type::Unknown` is not a disagreement here: it means a different error was
    /// already reported for the expression, and a second one about its type would
    /// say nothing about the builtin.
    pub fn accepts(self, ty: &crate::types::Type) -> bool {
        match self {
            ArgKind::Int => *ty == crate::types::Type::Int,
            ArgKind::Text => ty.is_text(),
            ArgKind::TextOrArray => {
                ty.is_text() || ty.is_array() || *ty == crate::types::Type::Bytes
            }
        }
    }
}

/// What a builtin accepts at `index`, or `None` when nothing is declared.
///
/// Keyed by name and position rather than carried on [`StdlibFunction`] because
/// only some positions of some builtins are pinned, and a field most entries
/// would leave empty is a field the next entry forgets to fill in.
///
/// The names here were checked against the calls in this repository before they
/// were written down — every `hash`, `sha256`, `ai.*`, `fs.*` and `web3.*` call
/// in `tests/`, `examples/`, `stdlib/` and `docs/` passes what its row below
/// expects — so the check refuses nothing that is currently written.
pub fn builtin_arg_kind(name: &str, index: usize) -> Option<ArgKind> {
    use ArgKind::*;
    match (name, index) {
        // Length: text to its terminator, or an array's length word.
        ("len", 0) => Some(TextOrArray),
        // Numbers, in the positions where the arithmetic or the exit status is.
        ("abs", 0) | ("sqrt", 0) | ("sleep", 0) | ("rand", 0) | ("exit", 0) => Some(Int),
        ("pow", 0 | 1) | ("min", 0 | 1) | ("max", 0 | 1) => Some(Int),
        // Text, because it is hashed, read, written, sent, or handed to a model.
        ("hash", 0) | ("keccak", 0) | ("sha256", 0) => Some(Text),
        ("ai.generate", 0) | ("ai.embed", 0) | ("ai.classify", 0) => Some(Text),
        ("fs.read", 0) | ("fs.delete", 0) | ("fs.write", 0 | 1) => Some(Text),
        ("web3.sign", 0) | ("web3.keccak", 0) | ("web3.balance", 0) | ("web3.send", 0) => {
            Some(Text)
        }
        ("string.contains", 0 | 1)
        | ("string.starts_with", 0 | 1)
        | ("string.ends_with", 0 | 1)
        | ("string.trim", 0) => Some(Text),
        // storage hooks are MVP numeric-slot based; typechecker special-cases these.
        // NOTE (metadata limitation): ArgKind is scalar and cannot express the real
        // storage_map_* distinctions (explicit mapId/key restricted to Int|Bool|Address;
        // value restricted to Int|U64|U256|Address|Bytes32|Bool). Compiler typechecker
        // enforces actual storage_map_* rules before this fallback.
        ("storage_get", 0) => Some(Int),
        ("storage_set", 0) => Some(Int),
        ("storage_set", 1) => Some(Int),
        ("storage_map_get", 0) => Some(Int),
        ("storage_map_get", 1) => Some(Int),
        ("storage_map_set", 0) => Some(Int),
        ("storage_map_set", 1) => Some(Int),
        ("storage_map_set", 2) => Some(Int),
        // Contract guard / gas hooks
        ("require", 0) => Some(Int),
        ("require", 1) => Some(Text),
        ("assert", 0) => Some(Int),
        ("revert", 0) => Some(Text),
        ("gas_charge", 0) => Some(Int),
        // emit arg is checked specially (must be event record)

        // `print`/`println`/`panic` are walked by `is_string_param_builtin`,
        // and `time`/`input`/`web3.wallet` take no arguments at all.
        _ => None,
    }
}

/// A builtin that is registered and callable-looking but cannot be called, and
/// why.
///
/// `web3.verify` is the case, and **the reason it is refused changed in RFC 0009
/// while the message did not** — which is worth recording, because for a while
/// this function told users something that had stopped being true.
///
/// It used to be refused for a calling-convention reason. A message and a
/// signature are both strings, a string *literal* pushed a `(ptr, len)` pair and a
/// host-returned string pushed a single NUL-terminated pointer, and no single
/// import signature accepted both. `web3.verify("hello", sig)` pushed three values
/// against a four-parameter import and `web3.verify(sig, sig)` pushed two, so
/// neither module assembled. The registry records a `param_count` of 2 and
/// something reads it, so the call passed the arity check and then failed at the
/// assembler — a valid-looking program producing an unloadable module, which is
/// the shape of failure this compiler has been removing one at a time. Refusing it
/// at the type checker named the cause.
///
/// RFC 0009 removed that cause: a literal is stored NUL-terminated, so both are
/// one pointer and two parameters accept either. The refusal stands, and it now has
/// a different and better reason — **verifying a signature is secp256k1
/// `ecrecover`, and JSON-RPC does not expose it.** `personal_sign` signs; nothing
/// verifies. So there is no host call to make, and the honest message is that
/// rather than a representation that no longer exists.
///
/// The compiler cannot know whether a future runtime grows the primitive, so the
/// refusal is a decision about what exists now, and the message says so.
pub fn uncallable_builtin(name: &str) -> Option<&'static str> {
    match name {
        "web3.verify" => Some(
            "verifying a signature is secp256k1 ecrecover, and JSON-RPC does not expose \
             it: `personal_sign` signs a message and nothing verifies one. The two \
             arguments would pass through fine - a string is one pointer on both sides \
             since RFC 0009 - so the blocker is the missing primitive, not the calling \
             convention. Until a runtime provides ecrecover, 'web3.verify' cannot be \
             called",
        ),
        _ => None,
    }
}

/// Check if a function name is a standard library function
pub fn is_stdlib(name: &str) -> bool {
    STDLIB_FUNCTIONS.iter().any(|f| f.name == name)
}

/// IR symbol of the internal WASM helper for a `string.*` utility builtin.
///
/// These builtins emit typed internal calls rather than host imports; codegen
/// injects the matching helper definitions from `codegen::string_helpers`.
pub fn string_helper_symbol(name: &str) -> Option<&'static str> {
    match name {
        "string.contains" => Some(crate::codegen::string_helpers::STR_CONTAINS_HELPER),
        "string.starts_with" => Some(crate::codegen::string_helpers::STR_STARTS_WITH_HELPER),
        "string.ends_with" => Some(crate::codegen::string_helpers::STR_ENDS_WITH_HELPER),
        "string.trim" => Some(crate::codegen::string_helpers::STR_TRIM_HELPER),
        _ => None,
    }
}

/// Builtins whose argument may be text.
///
/// `print` and `println` reach the runtime as two imports — `print_text` for a
/// pointer to NUL-terminated bytes, `print_int` for one number — and which is
/// used follows from the argument's type, so a value that is neither has no
/// import to go through. `panic` takes text only: a message read at an address
/// that was not a pointer is a message about the wrong thing, so it is walked
/// here and allowed text and nothing else.
///
/// `STDLIB_FUNCTIONS` records arity but not parameter types, so this and
/// [`builtin_arg_kind`] are where the type checker finds out what a builtin
/// accepts.
pub fn is_string_param_builtin(name: &str) -> bool {
    matches!(name, "print" | "println" | "panic")
}

/// Check if a function is a filesystem function
pub fn is_fs_function(name: &str) -> bool {
    matches!(name, "fs.read" | "fs.write" | "fs.delete")
}

/// Whether a builtin hands back a string.
///
/// This existed to distinguish a host string from a literal, because a host string
/// was one pointer and a literal was a `(ptr, len)` pair, and the type checker had to
/// know which it had before it could pick an import. RFC 0009 made a literal
/// NUL-terminated, so both are one pointer and the question has no answer any more:
/// every text value is `Type::String`.
///
/// It is kept as a function rather than deleted at the call sites because the
/// registry's `return_type` field is still the single place that knows which
/// builtins return text, and `builtin_return_type` reads the same field. Deleting
/// this one would mean two of its callers asking the registry a slightly different
/// question, which is how the two drifted apart the first time.
pub fn returns_host_string(name: &str) -> bool {
    get_stdlib_info(name)
        .map(|f| f.return_type == "string")
        .unwrap_or(false)
}

/// The static type a stdlib builtin returns, read from the same registry field
/// `returns_host_string` uses.
///
/// Lowering needs this to choose a host import: `print` reaches the runtime as
/// `print_int` with one value or as `print_text` with a pointer to
/// NUL-terminated bytes, so `print(abs(x))` is only correct if `abs` is known to
/// return an int. Returning `Unknown` here used to make lowering fall back to
/// the two-value import and emit a module that failed validation with a bare
/// "type mismatch in call", which is a much worse way to learn that `print` was
/// handed a number.
///
/// A name that is not in the registry is a user function, and those are resolved
/// from the function signatures instead; `Unknown` here means "not a builtin".
pub fn builtin_return_type(name: &str) -> crate::types::Type {
    match get_stdlib_info(name).map(|f| f.return_type) {
        Some("int") => crate::types::Type::Int,
        // Every builtin declared as returning a string returns host memory, and
        // since RFC 0009 a literal is stored the same way, so there is one type
        // for both.
        Some("string") => crate::types::Type::String,
        Some("bool") => crate::types::Type::Bool,
        // `void` builtins leave no value behind, and an unknown name is not a
        // builtin at all.
        _ => crate::types::Type::Unknown,
    }
}

/// STEP 52: Check if a function is an AI function
pub fn is_ai(name: &str) -> bool {
    matches!(name, "ai.generate" | "ai.embed" | "ai.classify")
}

/// STEP 53: Check if a function is a Web3 function
pub fn is_web3(name: &str) -> bool {
    matches!(
        name,
        "web3.wallet" | "web3.sign" | "web3.verify" | "web3.keccak" | "web3.balance" | "web3.send"
    )
}

/// Get information about a stdlib function
pub fn get_stdlib_info(name: &str) -> Option<&'static StdlibFunction> {
    STDLIB_FUNCTIONS.iter().find(|f| f.name == name)
}

/// Get all stdlib functions by category
pub fn get_by_category(category: StdlibCategory) -> Vec<&'static StdlibFunction> {
    STDLIB_FUNCTIONS
        .iter()
        .filter(|f| f.category == category)
        .collect()
}

/// Canonical ABI metadata for a source builtin name.
pub fn source_abi(name: &str) -> Option<&'static SourceBuiltinAbi> {
    get_stdlib_info(name).map(|f| &f.abi)
}

/// Whether a source builtin is callable from ASTRIXA source (compile-time).
pub fn is_source_callable(name: &str) -> bool {
    matches!(
        source_abi(name),
        Some(SourceBuiltinAbi {
            callability: SourceCallability::Callable,
            ..
        })
    )
}

/// Internal compiler-emitted import metadata (e.g. string_eq). Not source builtins.
pub fn internal_import(symbol: &str) -> Option<&'static InternalImport> {
    INTERNAL_IMPORTS.iter().find(|i| i.symbol == symbol)
}

/// Known codegen import declaration by symbol (includes internal + legacy codegen-known
/// mappings such as web3.verify). Does not imply source reachability.
pub fn known_codegen_import(symbol: &str) -> Option<&'static KnownCodegenImport> {
    KNOWN_CODEGEN_IMPORTS.iter().find(|i| i.symbol == symbol)
}

/// Resolve the fixed import declaration for a source builtin when it has one.
pub fn source_fixed_import(name: &str) -> Option<WasmImportDecl> {
    match source_abi(name)?.wasm_mapping {
        WasmImportMapping::Fixed(FixedImport { import }) => Some(import),
        WasmImportMapping::Variants(_) | WasmImportMapping::NoDirectImport(_) => None,
    }
}

/// Format a Wasm import declaration as WAT import text (behavior-preserving helper).
pub fn format_wasm_import(decl: &WasmImportDecl) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "  (import \"{}\" \"{}\" (func ${}",
        decl.module, decl.name, decl.wasm_func_name
    ));
    if !decl.params.is_empty() {
        out.push_str(" (param");
        for p in decl.params {
            match p {
                WasmVal::I32 => out.push_str(" i32"),
            }
        }
        out.push(')');
    }
    if !decl.results.is_empty() {
        out.push_str(" (result");
        for r in decl.results {
            match r {
                WasmVal::I32 => out.push_str(" i32"),
            }
        }
        out.push(')');
    }
    out.push_str("))\n");
    out
}

/// Validate internal metadata invariants (tests/debug assertions).
pub fn validate_metadata_consistency() -> Result<(), String> {
    for f in STDLIB_FUNCTIONS {
        let abi = &f.abi;
        // args length must match source param_count (declared signature). Variable-arity
        // builtins are represented by their declared primary signature only and are
        // specially validated by typechecker/lowering behavior/tests.
        // Accepted call forms (actual behavior): require(cond[, msg]) => 1 or 2 args;
        // assert(cond) => 1 arg; revert([msg]) => 0 or 1 arg.
        // This metadata does not fully encode those alternate arities.
        let variable_arity = matches!(f.name, "require" | "revert");
        if !variable_arity && abi.args.len() != f.param_count {
            return Err(format!(
                "{}: abi.args len {} != param_count {}",
                f.name,
                abi.args.len(),
                f.param_count
            ));
        }
        if variable_arity && abi.args.len() < f.param_count {
            return Err(format!(
                "{}: abi.args len {} < param_count {}",
                f.name,
                abi.args.len(),
                f.param_count
            ));
        }
        // return type mapping consistency
        let expected_rt = match f.return_type {
            "int" | "string" => AbiValueKind::Int,
            "bool" => AbiValueKind::Bool,
            "void" => AbiValueKind::Void,
            _ => return Err(format!("{}: unknown return_type {}", f.name, f.return_type)),
        };
        let expected_wasm_results: &[WasmVal] = match expected_rt {
            AbiValueKind::Int | AbiValueKind::String | AbiValueKind::Bool => R_I32,
            AbiValueKind::Void => R_NONE,
        };
        // source callability vs mapping
        match (&abi.callability, &abi.wasm_mapping) {
            (SourceCallability::CompileTimeRejected { .. }, WasmImportMapping::Fixed(_)) => {
                // allowed as codegen-known legacy mapping but must NOT be treated as source-reachable
            }
            (SourceCallability::CompileTimeRejected { .. }, WasmImportMapping::Variants(_)) => {
                return Err(format!(
                    "{}: rejected source builtin must not have variant mapping",
                    f.name
                ));
            }
            (
                SourceCallability::CompileTimeRejected { .. },
                WasmImportMapping::NoDirectImport(_),
            ) => {}
            (SourceCallability::Callable, WasmImportMapping::Fixed(FixedImport { import })) => {
                if import.results != expected_wasm_results {
                    return Err(format!("{}: fixed import result mismatch", f.name));
                }
            }
            (SourceCallability::Callable, WasmImportMapping::Variants(v)) => {
                if v.variants.is_empty() {
                    return Err(format!("{}: empty variants", f.name));
                }
                if !v
                    .variants
                    .iter()
                    .any(|vv| vv.symbol == v.default_variant_symbol)
                {
                    return Err(format!("{}: default variant not present", f.name));
                }
                for vv in v.variants {
                    if vv.import.results != expected_wasm_results {
                        return Err(format!("{}: variant {} result mismatch", f.name, vv.symbol));
                    }
                    if known_codegen_import(vv.symbol).is_none() {
                        return Err(format!(
                            "{}: variant symbol {} missing from KNOWN_CODEGEN_IMPORTS",
                            f.name, vv.symbol
                        ));
                    }
                }
            }
            (SourceCallability::Callable, WasmImportMapping::NoDirectImport(reason)) => {
                let allowed = match reason {
                    NoDirectImportReason::LoweredToControlFlowAndPanic => {
                        matches!(f.name, "require" | "assert" | "revert")
                    }
                    NoDirectImportReason::InternalWasmHelper => {
                        string_helper_symbol(f.name).is_some()
                    }
                    NoDirectImportReason::ReservedUnmapped => false,
                };
                if !allowed {
                    return Err(format!(
                        "{}: callable source builtin missing direct import mapping",
                        f.name
                    ));
                }
            }
        }
    }

    // Internal imports must not collide with source builtins.
    for i in INTERNAL_IMPORTS {
        if is_stdlib(i.symbol) {
            return Err(format!(
                "internal import {} must not be a source builtin",
                i.symbol
            ));
        }
        if known_codegen_import(i.symbol).is_none() {
            return Err(format!(
                "internal import {} missing KNOWN_CODEGEN_IMPORTS entry",
                i.symbol
            ));
        }
    }

    // Known codegen imports must have unique symbols.
    let mut seen = std::collections::BTreeSet::new();
    for k in KNOWN_CODEGEN_IMPORTS {
        if !seen.insert(k.symbol) {
            return Err(format!(
                "duplicate KNOWN_CODEGEN_IMPORTS symbol {}",
                k.symbol
            ));
        }
        // `symbol` is the IR/codegen lookup key (may contain dots for namespaced builtins).
        // `decl.name`/`wasm_func_name` are the WASM import names.
        if k.symbol.contains('.') {
            let expected = k.symbol.replace('.', "_");
            if k.decl.name != expected || k.decl.wasm_func_name != expected {
                return Err(format!(
                    "{}: dotted symbol must map to underscored wasm import names",
                    k.symbol
                ));
            }
        } else {
            if k.decl.name != k.symbol {
                return Err(format!(
                    "{}: decl.name must match symbol for current codegen parity",
                    k.symbol
                ));
            }
            if k.decl.wasm_func_name != k.symbol {
                return Err(format!(
                    "{}: decl.wasm_func_name must match symbol for current codegen parity",
                    k.symbol
                ));
            }
        }
        if k.decl.module != "env" {
            return Err(format!("{}: module must be env", k.symbol));
        }
    }

    // Observed runtime-only names must not be source builtins.
    for o in OBSERVED_RUNTIME_IMPORTS {
        if is_stdlib(o.symbol) {
            return Err(format!(
                "observed runtime import {} must not be promoted to source builtin",
                o.symbol
            ));
        }
    }
    Ok(())
}

// --- ABI metadata (M1-B) -------------------------------------------------
// Canonical import/mapping metadata for source builtins. Existing public fields
// on StdlibFunction remain the source of truth for name/param_count/return_type
// and are validated against this metadata by tests.

const P_I32: &[WasmVal] = &[WasmVal::I32];
const P_I32_I32: &[WasmVal] = &[WasmVal::I32, WasmVal::I32];
const P_I32_I32_I32: &[WasmVal] = &[WasmVal::I32, WasmVal::I32, WasmVal::I32];
const P_NONE: &[WasmVal] = &[];
const R_I32: &[WasmVal] = &[WasmVal::I32];
const R_NONE: &[WasmVal] = &[];

const fn import(
    name: &'static str,
    wasm_func_name: &'static str,
    params: &'static [WasmVal],
    results: &'static [WasmVal],
) -> WasmImportDecl {
    WasmImportDecl {
        module: "env",
        name,
        wasm_func_name,
        params,
        results,
    }
}
const fn fixed(
    name: &'static str,
    wasm_func_name: &'static str,
    params: &'static [WasmVal],
    results: &'static [WasmVal],
) -> WasmImportMapping {
    WasmImportMapping::Fixed(FixedImport {
        import: import(name, wasm_func_name, params, results),
    })
}
const fn no_direct(reason: NoDirectImportReason) -> WasmImportMapping {
    WasmImportMapping::NoDirectImport(reason)
}
const fn arg(kind: Option<ArgKind>) -> SourceArgSpec {
    SourceArgSpec { kind }
}
const fn cap(
    profile: RuntimeProfile,
    mode: CapabilityMode,
    capability: Option<&'static str>,
) -> ProfileCapability {
    ProfileCapability {
        profile,
        mode,
        capability,
    }
}

const NO_ARGS: &[SourceArgSpec] = &[];
const A_INT: &[SourceArgSpec] = &[arg(Some(ArgKind::Int))];
const A_STR: &[SourceArgSpec] = &[arg(Some(ArgKind::Text))];
const A_ANY: &[SourceArgSpec] = &[arg(None)];
const A_INT_INT: &[SourceArgSpec] = &[arg(Some(ArgKind::Int)), arg(Some(ArgKind::Int))];
const A_INT_STR: &[SourceArgSpec] = &[arg(Some(ArgKind::Int)), arg(Some(ArgKind::Text))];
const A_STR_STR: &[SourceArgSpec] = &[arg(Some(ArgKind::Text)), arg(Some(ArgKind::Text))];
const A_INT_INT_INT: &[SourceArgSpec] = &[
    arg(Some(ArgKind::Int)),
    arg(Some(ArgKind::Int)),
    arg(Some(ArgKind::Int)),
];

const CAP_NONE: &[ProfileCapability] = &[];
const CAP_IO_OPEN: &[ProfileCapability] = &[
    cap(RuntimeProfile::AppOpen, CapabilityMode::None, None),
    cap(
        RuntimeProfile::SecureApp,
        CapabilityMode::Required,
        Some("io.input"),
    ),
];
const CAP_FS_READ: &[ProfileCapability] = &[
    cap(RuntimeProfile::AppOpen, CapabilityMode::None, None),
    cap(
        RuntimeProfile::SecureApp,
        CapabilityMode::Required,
        Some("fs.read"),
    ),
];
const CAP_FS_WRITE: &[ProfileCapability] = &[
    cap(RuntimeProfile::AppOpen, CapabilityMode::None, None),
    cap(
        RuntimeProfile::SecureApp,
        CapabilityMode::Required,
        Some("fs.write"),
    ),
];
const CAP_FS_DELETE: &[ProfileCapability] = &[
    cap(RuntimeProfile::AppOpen, CapabilityMode::None, None),
    cap(
        RuntimeProfile::SecureApp,
        CapabilityMode::Required,
        Some("fs.delete"),
    ),
];
const CAP_TIME: &[ProfileCapability] = &[
    cap(RuntimeProfile::AppOpen, CapabilityMode::None, None),
    cap(
        RuntimeProfile::SecureApp,
        CapabilityMode::Required,
        Some("time.now"),
    ),
];
const CAP_SLEEP: &[ProfileCapability] = &[
    cap(RuntimeProfile::AppOpen, CapabilityMode::None, None),
    cap(
        RuntimeProfile::SecureApp,
        CapabilityMode::Required,
        Some("time.sleep"),
    ),
];
const CAP_RAND: &[ProfileCapability] = &[
    cap(RuntimeProfile::AppOpen, CapabilityMode::None, None),
    cap(
        RuntimeProfile::SecureApp,
        CapabilityMode::Required,
        Some("random.secure"),
    ),
];
const CAP_AI: &[ProfileCapability] = &[
    cap(RuntimeProfile::AppOpen, CapabilityMode::None, None),
    cap(
        RuntimeProfile::SecureApp,
        CapabilityMode::RequiredForLiveModeOnly,
        Some("ai.call"),
    ),
];
const CAP_WEB3_SIGN: &[ProfileCapability] = &[
    cap(RuntimeProfile::AppOpen, CapabilityMode::None, None),
    cap(
        RuntimeProfile::SecureApp,
        CapabilityMode::Required,
        Some("web3.sign"),
    ),
];
const CAP_WEB3_SEND: &[ProfileCapability] = &[
    cap(RuntimeProfile::AppOpen, CapabilityMode::None, None),
    cap(
        RuntimeProfile::SecureApp,
        CapabilityMode::Required,
        Some("web3.send"),
    ),
];
const CAP_WEB3_BALANCE: &[ProfileCapability] = &[
    cap(RuntimeProfile::AppOpen, CapabilityMode::None, None),
    cap(
        RuntimeProfile::SecureApp,
        CapabilityMode::Required,
        Some("web3.balance"),
    ),
];

const PRINT_VARIANTS: &[ImportVariant] = &[
    ImportVariant {
        symbol: "print_text",
        when: VariantWhen::Arg0TextLike,
        import: import("print_text", "print_text", P_I32, R_NONE),
    },
    ImportVariant {
        symbol: "print_int",
        when: VariantWhen::Arg0IntOrBool,
        import: import("print_int", "print_int", P_I32, R_NONE),
    },
];
const PRINTLN_VARIANTS: &[ImportVariant] = &[
    ImportVariant {
        symbol: "println_text",
        when: VariantWhen::Arg0TextLike,
        import: import("println_text", "println_text", P_I32, R_NONE),
    },
    ImportVariant {
        symbol: "println_int",
        when: VariantWhen::Arg0IntOrBool,
        import: import("println_int", "println_int", P_I32, R_NONE),
    },
];
const PRINT_MAPPING: WasmImportMapping = WasmImportMapping::Variants(VariantImportMapping {
    selector: MappingSelector::Arg0TypeTextOrInt,
    variants: PRINT_VARIANTS,
    default_variant_symbol: "print_int",
});
const PRINTLN_MAPPING: WasmImportMapping = WasmImportMapping::Variants(VariantImportMapping {
    selector: MappingSelector::Arg0TypeTextOrInt,
    variants: PRINTLN_VARIANTS,
    default_variant_symbol: "println_int",
});

/// Compiler-emitted internal imports (not source-level builtins).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InternalImport {
    pub symbol: &'static str,
    pub import: WasmImportDecl,
    pub emitted_by: &'static str,
    pub note: &'static str,
}

pub const INTERNAL_IMPORTS: &[InternalImport] = &[InternalImport {
    symbol: "string_eq",
    import: import("string_eq", "string_eq", P_I32_I32, R_I32),
    emitted_by: "lowering (text == / !=)",
    note: "internal compiler-emitted equality import; not a source builtin",
}];

/// Optional runtime-observed import names (non-canonical). Not used for
/// source validation or codegen decisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeObservedImport {
    pub symbol: &'static str,
    pub module: &'static str,
    pub profile: RuntimeProfile,
    pub note: &'static str,
}

pub const OBSERVED_RUNTIME_IMPORTS: &[RuntimeObservedImport] = &[
    // Contract-runner-only observed names (stubs/experimental hooks). Not source APIs.
    RuntimeObservedImport {
        symbol: "ai_ask",
        module: "env",
        profile: RuntimeProfile::ContractRunner,
        note: "runner-only stub; not a source builtin",
    },
    RuntimeObservedImport {
        symbol: "web3_get_balance",
        module: "env",
        profile: RuntimeProfile::ContractRunner,
        note: "runner-only stub; not a source builtin",
    },
    RuntimeObservedImport {
        symbol: "web3_transfer",
        module: "env",
        profile: RuntimeProfile::ContractRunner,
        note: "runner-only stub; not a source builtin",
    },
    RuntimeObservedImport {
        symbol: "web3_call",
        module: "env",
        profile: RuntimeProfile::ContractRunner,
        note: "runner-only stub; not a source builtin",
    },
    RuntimeObservedImport {
        symbol: "web3_gas_price",
        module: "env",
        profile: RuntimeProfile::ContractRunner,
        note: "runner-only stub; not a source builtin",
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnownCodegenImport {
    pub symbol: &'static str,
    pub decl: WasmImportDecl,
    pub source_reachable: bool,
    pub note: &'static str,
}

pub const KNOWN_CODEGEN_IMPORTS: &[KnownCodegenImport] = &[
    KnownCodegenImport {
        symbol: "print_text",
        decl: import("print_text", "print_text", P_I32, R_NONE),
        source_reachable: true,
        note: "print/println text variant",
    },
    KnownCodegenImport {
        symbol: "println_text",
        decl: import("println_text", "println_text", P_I32, R_NONE),
        source_reachable: true,
        note: "print/println text variant",
    },
    KnownCodegenImport {
        symbol: "print_int",
        decl: import("print_int", "print_int", P_I32, R_NONE),
        source_reachable: true,
        note: "print/println int variant",
    },
    KnownCodegenImport {
        symbol: "println_int",
        decl: import("println_int", "println_int", P_I32, R_NONE),
        source_reachable: true,
        note: "print/println int variant",
    },
    KnownCodegenImport {
        symbol: "input",
        decl: import("input", "input", P_NONE, R_I32),
        source_reachable: true,
        note: "",
    },
    KnownCodegenImport {
        symbol: "len",
        decl: import("len", "len", P_I32, R_I32),
        source_reachable: true,
        note: "",
    },
    KnownCodegenImport {
        symbol: "string_eq",
        decl: import("string_eq", "string_eq", P_I32_I32, R_I32),
        source_reachable: false,
        note: "internal compiler-emitted; not a source builtin",
    },
    KnownCodegenImport {
        symbol: "exit",
        decl: import("exit", "exit", P_I32, R_NONE),
        source_reachable: true,
        note: "",
    },
    KnownCodegenImport {
        symbol: "panic",
        decl: import("panic", "panic", P_I32, R_NONE),
        source_reachable: true,
        note: "",
    },
    KnownCodegenImport {
        symbol: "emit",
        decl: import("emit", "emit", P_I32, R_NONE),
        source_reachable: true,
        note: "experimental hook; source builtin exists",
    },
    KnownCodegenImport {
        symbol: "storage_get",
        decl: import("storage_get", "storage_get", P_I32, R_I32),
        source_reachable: true,
        note: "experimental hook",
    },
    KnownCodegenImport {
        symbol: "storage_set",
        decl: import("storage_set", "storage_set", P_I32_I32, R_NONE),
        source_reachable: true,
        note: "experimental hook",
    },
    KnownCodegenImport {
        symbol: "storage_map_get",
        decl: import("storage_map_get", "storage_map_get", P_I32_I32, R_I32),
        source_reachable: true,
        note: "experimental hook",
    },
    KnownCodegenImport {
        symbol: "storage_map_set",
        decl: import("storage_map_set", "storage_map_set", P_I32_I32_I32, R_NONE),
        source_reachable: true,
        note: "experimental hook",
    },
    KnownCodegenImport {
        symbol: "gas_left",
        decl: import("gas_left", "gas_left", P_NONE, R_I32),
        source_reachable: true,
        note: "experimental hook",
    },
    KnownCodegenImport {
        symbol: "gas_charge",
        decl: import("gas_charge", "gas_charge", P_I32, R_NONE),
        source_reachable: true,
        note: "experimental hook",
    },
    KnownCodegenImport {
        symbol: "abs",
        decl: import("abs", "abs", P_I32, R_I32),
        source_reachable: true,
        note: "",
    },
    KnownCodegenImport {
        symbol: "pow",
        decl: import("pow", "pow", P_I32_I32, R_I32),
        source_reachable: true,
        note: "",
    },
    KnownCodegenImport {
        symbol: "sqrt",
        decl: import("sqrt", "sqrt", P_I32, R_I32),
        source_reachable: true,
        note: "",
    },
    KnownCodegenImport {
        symbol: "min",
        decl: import("min", "min", P_I32_I32, R_I32),
        source_reachable: true,
        note: "",
    },
    KnownCodegenImport {
        symbol: "max",
        decl: import("max", "max", P_I32_I32, R_I32),
        source_reachable: true,
        note: "",
    },
    KnownCodegenImport {
        symbol: "rand",
        decl: import("rand", "rand", P_I32, R_I32),
        source_reachable: true,
        note: "",
    },
    KnownCodegenImport {
        symbol: "time",
        decl: import("time", "time", P_NONE, R_I32),
        source_reachable: true,
        note: "",
    },
    KnownCodegenImport {
        symbol: "sleep",
        decl: import("sleep", "sleep", P_I32, R_NONE),
        source_reachable: true,
        note: "",
    },
    KnownCodegenImport {
        symbol: "hash",
        decl: import("hash", "hash", P_I32, R_I32),
        source_reachable: true,
        note: "legacy alias",
    },
    KnownCodegenImport {
        symbol: "keccak",
        decl: import("keccak", "keccak", P_I32, R_I32),
        source_reachable: true,
        note: "approximation; see ABI metadata",
    },
    KnownCodegenImport {
        symbol: "sha256",
        decl: import("sha256", "sha256", P_I32, R_I32),
        source_reachable: true,
        note: "",
    },
    KnownCodegenImport {
        symbol: "ai.generate",
        decl: import("ai_generate", "ai_generate", P_I32, R_I32),
        source_reachable: true,
        note: "",
    },
    KnownCodegenImport {
        symbol: "ai.embed",
        decl: import("ai_embed", "ai_embed", P_I32, R_I32),
        source_reachable: true,
        note: "",
    },
    KnownCodegenImport {
        symbol: "ai.classify",
        decl: import("ai_classify", "ai_classify", P_I32, R_I32),
        source_reachable: true,
        note: "",
    },
    KnownCodegenImport {
        symbol: "web3.wallet",
        decl: import("web3_wallet", "web3_wallet", P_NONE, R_I32),
        source_reachable: true,
        note: "",
    },
    KnownCodegenImport {
        symbol: "web3.sign",
        decl: import("web3_sign", "web3_sign", P_I32, R_I32),
        source_reachable: true,
        note: "",
    },
    KnownCodegenImport {
        symbol: "web3.verify",
        decl: import("web3_verify", "web3_verify", P_I32_I32, R_I32),
        source_reachable: false,
        note: "codegen-known legacy mapping; source call is compile-time rejected",
    },
    KnownCodegenImport {
        symbol: "web3.keccak",
        decl: import("web3_keccak", "web3_keccak", P_I32, R_I32),
        source_reachable: true,
        note: "approximation; see ABI metadata",
    },
    KnownCodegenImport {
        symbol: "web3.balance",
        decl: import("web3_balance", "web3_balance", P_I32, R_I32),
        source_reachable: true,
        note: "",
    },
    KnownCodegenImport {
        symbol: "web3.send",
        decl: import("web3_send", "web3_send", P_I32, R_I32),
        source_reachable: true,
        note: "",
    },
    KnownCodegenImport {
        symbol: "fs.read",
        decl: import("fs_read", "fs_read", P_I32, R_I32),
        source_reachable: true,
        note: "",
    },
    KnownCodegenImport {
        symbol: "fs.write",
        decl: import("fs_write", "fs_write", P_I32_I32, R_I32),
        source_reachable: true,
        note: "",
    },
    KnownCodegenImport {
        symbol: "fs.delete",
        decl: import("fs_delete", "fs_delete", P_I32, R_I32),
        source_reachable: true,
        note: "",
    },
];
/// Registry of all standard library functions
/// Registry of all standard library functions
pub static STDLIB_FUNCTIONS: &[StdlibFunction] = &[
    // ==========================================
    // CORE FUNCTIONS (Always available)
    // ==========================================
    StdlibFunction {
        name: "print",
        category: StdlibCategory::Core,
        description: "Print a value to stdout (no newline)",
        param_count: 1,
        return_type: "void",
        abi: SourceBuiltinAbi {
            args: A_ANY,
            callability: SourceCallability::Callable,
            wasm_mapping: PRINT_MAPPING,
            capability: CAP_NONE,
            determinism: DeterminismClass::HostEffect,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "println",
        category: StdlibCategory::Core,
        description: "Print a value to stdout with newline",
        param_count: 1,
        return_type: "void",
        abi: SourceBuiltinAbi {
            args: A_ANY,
            callability: SourceCallability::Callable,
            wasm_mapping: PRINTLN_MAPPING,
            capability: CAP_NONE,
            determinism: DeterminismClass::HostEffect,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "input",
        category: StdlibCategory::Core,
        description: "Read a line from stdin",
        param_count: 0,
        return_type: "string",
        abi: SourceBuiltinAbi {
            args: NO_ARGS,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("input","input",P_NONE,R_I32),
            capability: CAP_IO_OPEN,
            determinism: DeterminismClass::HostEffect,
            support: SupportStatus::LegacyCompatible,
        },
    },
    StdlibFunction {
        name: "len",
        category: StdlibCategory::Core,
        description: "Get length of a string or array",
        param_count: 1,
        return_type: "int",
        abi: SourceBuiltinAbi {
            args: A_STR,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("len","len",P_I32,R_I32),
            capability: CAP_NONE,
            determinism: DeterminismClass::Deterministic,
            support: SupportStatus::Supported,
        },
    },
    // `panic` was reachable as an AST builtin and listed by
    // `is_string_param_builtin`, but absent here. That is harmless while nothing
    // consults the registry to decide whether a name exists, and stops being
    // harmless the moment something does - which is how it would be missed.,
    StdlibFunction {
        name: "panic",
        category: StdlibCategory::Core,
        description: "Abort with a message",
        param_count: 1,
        return_type: "void",
        abi: SourceBuiltinAbi {
            args: A_STR,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("panic", "panic", P_I32, R_NONE),
            capability: CAP_NONE,
            determinism: DeterminismClass::HostEffect,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "require",
        category: StdlibCategory::Core,
        description: "Abort if condition is false (contract guard); optional message",
        param_count: 2,
        return_type: "void",
        abi: SourceBuiltinAbi {
            args: A_INT_STR,
            callability: SourceCallability::Callable,
            wasm_mapping: no_direct(NoDirectImportReason::LoweredToControlFlowAndPanic),
            capability: CAP_NONE,
            determinism: DeterminismClass::Deterministic,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "assert",
        category: StdlibCategory::Core,
        description: "Abort if condition is false (contract guard alias)",
        param_count: 1,
        return_type: "void",
        abi: SourceBuiltinAbi {
            args: A_INT,
            callability: SourceCallability::Callable,
            wasm_mapping: no_direct(NoDirectImportReason::LoweredToControlFlowAndPanic),
            capability: CAP_NONE,
            determinism: DeterminismClass::Deterministic,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "revert",
        category: StdlibCategory::Core,
        description: "Abort execution (optional message)",
        param_count: 1,
        return_type: "void",
        abi: SourceBuiltinAbi {
            args: A_STR,
            callability: SourceCallability::Callable,
            wasm_mapping: no_direct(NoDirectImportReason::LoweredToControlFlowAndPanic),
            capability: CAP_NONE,
            determinism: DeterminismClass::Deterministic,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "emit",
        category: StdlibCategory::Core,
        description: "Emit a contract event (MVP runtime hook)",
        param_count: 1,
        return_type: "void",
        abi: SourceBuiltinAbi {
            args: A_ANY,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("emit","emit",P_I32,R_NONE),
            capability: CAP_NONE,
            determinism: DeterminismClass::HostEffect,
            support: SupportStatus::Experimental,
        },
    },
    StdlibFunction {
        name: "storage_get",
        category: StdlibCategory::Core,
        description: "Read a deterministic contract state key (returns 0 when missing)",
        param_count: 1,
        return_type: "int",
        abi: SourceBuiltinAbi {
            args: A_INT,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("storage_get","storage_get",P_I32,R_I32),
            capability: CAP_NONE,
            determinism: DeterminismClass::HostEffect,
            support: SupportStatus::Experimental,
        },
    },
    StdlibFunction {
        name: "storage_set",
        category: StdlibCategory::Core,
        description: "Write a deterministic contract state key",
        param_count: 2,
        return_type: "void",
        abi: SourceBuiltinAbi {
            args: A_INT_INT,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("storage_set","storage_set",P_I32_I32,R_NONE),
            capability: CAP_NONE,
            determinism: DeterminismClass::HostEffect,
            support: SupportStatus::Experimental,
        },
    },
    StdlibFunction {
        name: "storage_map_get",
        category: StdlibCategory::Core,
        description: "Read a deterministic contract mapping slot (returns 0 when missing; map read is Int in MVP). Args: mapId, key. Explicit mapId (arg0) allowed: Int/Bool/Address; rejected: U64/U256/Bytes32/String/Bytes. Key (arg1) allowed: Int/Bool/Address; rejected: U64/U256/Bytes32/String/Bytes. Indexed map ops use a compiler-generated map base handle (not an explicit source-level mapId) but share key/value restrictions. WASM ABI remains i32-based; runtime logical parity established for supported i32-domain inputs only (secure runtime internal normalization differs from open/contract).",
        param_count: 2,
        return_type: "int",
        abi: SourceBuiltinAbi {
            // Metadata limitation: ArgKind cannot express Int|Bool|Address mapId/key unions.
            // Compiler typechecker enforces actual rules (storage_map_* special-cases) before builtin_arg_kind fallback.
            args: A_INT_INT,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("storage_map_get","storage_map_get",P_I32_I32,R_I32),
            capability: CAP_NONE,
            determinism: DeterminismClass::HostEffect,
            support: SupportStatus::Experimental,
        },
    },
    StdlibFunction {
        name: "storage_map_set",
        category: StdlibCategory::Core,
        description: "Write a deterministic contract mapping slot. Args: mapId, key, value. Explicit mapId (arg0) allowed: Int/Bool/Address; rejected: U64/U256/Bytes32/String/Bytes. Key (arg1) allowed: Int/Bool/Address; rejected: U64/U256/Bytes32/String/Bytes. Value (arg2) allowed: Int/U64/U256/Address/Bytes32/Bool; rejected: String/Bytes. Indexed map ops use a compiler-generated map base handle (not an explicit source-level mapId) but share key/value restrictions. WASM ABI remains i32-based; runtime logical parity established for supported i32-domain inputs only (secure runtime internal normalization differs from open/contract).",
        param_count: 3,
        return_type: "void",
        abi: SourceBuiltinAbi {
            // Metadata limitation: ArgKind cannot express mapId/key/value union distinctions accurately.
            // Compiler typechecker enforces actual rules (storage_map_* special-cases) before builtin_arg_kind fallback.
            args: A_INT_INT_INT,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("storage_map_set","storage_map_set",P_I32_I32_I32,R_NONE),
            capability: CAP_NONE,
            determinism: DeterminismClass::HostEffect,
            support: SupportStatus::Experimental,
        },
    },
    StdlibFunction {
        name: "gas_left",
        category: StdlibCategory::Core,
        description: "Read remaining deterministic gas units (contract runtime hook)",
        param_count: 0,
        return_type: "int",
        abi: SourceBuiltinAbi {
            args: NO_ARGS,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("gas_left","gas_left",P_NONE,R_I32),
            capability: CAP_NONE,
            determinism: DeterminismClass::HostEffect,
            support: SupportStatus::Experimental,
        },
    },
    StdlibFunction {
        name: "gas_charge",
        category: StdlibCategory::Core,
        description: "Charge deterministic gas units (traps on exhaustion)",
        param_count: 1,
        return_type: "void",
        abi: SourceBuiltinAbi {
            args: A_INT,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("gas_charge","gas_charge",P_I32,R_NONE),
            capability: CAP_NONE,
            determinism: DeterminismClass::HostEffect,
            support: SupportStatus::Experimental,
        },
    },
    StdlibFunction {
        name: "exit",
        category: StdlibCategory::Core,
        description: "Exit the program with status code",
        param_count: 1,
        return_type: "void",
        abi: SourceBuiltinAbi {
            args: A_INT,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("exit","exit",P_I32,R_NONE),
            capability: CAP_NONE,
            determinism: DeterminismClass::HostEffect,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "string.contains",
        category: StdlibCategory::String,
        description: "Return true when a string contains a substring",
        param_count: 2,
        return_type: "bool",
        abi: SourceBuiltinAbi {
            args: A_STR_STR,
            callability: SourceCallability::Callable,
            wasm_mapping: no_direct(NoDirectImportReason::InternalWasmHelper),
            capability: CAP_NONE,
            determinism: DeterminismClass::Deterministic,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "string.starts_with",
        category: StdlibCategory::String,
        description: "Return true when a string begins with a prefix",
        param_count: 2,
        return_type: "bool",
        abi: SourceBuiltinAbi {
            args: A_STR_STR,
            callability: SourceCallability::Callable,
            wasm_mapping: no_direct(NoDirectImportReason::InternalWasmHelper),
            capability: CAP_NONE,
            determinism: DeterminismClass::Deterministic,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "string.ends_with",
        category: StdlibCategory::String,
        description: "Return true when a string ends with a suffix",
        param_count: 2,
        return_type: "bool",
        abi: SourceBuiltinAbi {
            args: A_STR_STR,
            callability: SourceCallability::Callable,
            wasm_mapping: no_direct(NoDirectImportReason::InternalWasmHelper),
            capability: CAP_NONE,
            determinism: DeterminismClass::Deterministic,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "string.trim",
        category: StdlibCategory::String,
        description: "Return a copy with leading and trailing ASCII whitespace removed",
        param_count: 1,
        return_type: "string",
        abi: SourceBuiltinAbi {
            args: A_STR,
            callability: SourceCallability::Callable,
            wasm_mapping: no_direct(NoDirectImportReason::InternalWasmHelper),
            capability: CAP_NONE,
            determinism: DeterminismClass::Deterministic,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "abs",
        category: StdlibCategory::Math,
        description: "Absolute value of a number",
        param_count: 1,
        return_type: "int",
        abi: SourceBuiltinAbi {
            args: A_INT,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("abs","abs",P_I32,R_I32),
            capability: CAP_NONE,
            determinism: DeterminismClass::Deterministic,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "pow",
        category: StdlibCategory::Math,
        description: "Raise base to exponent (base^exp)",
        param_count: 2,
        return_type: "int",
        abi: SourceBuiltinAbi {
            args: A_INT_INT,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("pow","pow",P_I32_I32,R_I32),
            capability: CAP_NONE,
            determinism: DeterminismClass::Deterministic,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "sqrt",
        category: StdlibCategory::Math,
        description: "Square root of a number",
        param_count: 1,
        return_type: "int",
        abi: SourceBuiltinAbi {
            args: A_INT,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("sqrt","sqrt",P_I32,R_I32),
            capability: CAP_NONE,
            determinism: DeterminismClass::Deterministic,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "min",
        category: StdlibCategory::Math,
        description: "Minimum of two numbers",
        param_count: 2,
        return_type: "int",
        abi: SourceBuiltinAbi {
            args: A_INT_INT,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("min","min",P_I32_I32,R_I32),
            capability: CAP_NONE,
            determinism: DeterminismClass::Deterministic,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "max",
        category: StdlibCategory::Math,
        description: "Maximum of two numbers",
        param_count: 2,
        return_type: "int",
        abi: SourceBuiltinAbi {
            args: A_INT_INT,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("max","max",P_I32_I32,R_I32),
            capability: CAP_NONE,
            determinism: DeterminismClass::Deterministic,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "rand",
        category: StdlibCategory::Math,
        description: "Random integer in range [0, max)",
        param_count: 1,
        return_type: "int",
        abi: SourceBuiltinAbi {
            args: A_INT,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("rand","rand",P_I32,R_I32),
            capability: CAP_RAND,
            determinism: DeterminismClass::Nondeterministic,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "time",
        category: StdlibCategory::Time,
        description: "Current Unix timestamp in seconds",
        param_count: 0,
        return_type: "int",
        abi: SourceBuiltinAbi {
            args: NO_ARGS,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("time","time",P_NONE,R_I32),
            capability: CAP_TIME,
            determinism: DeterminismClass::Nondeterministic,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "sleep",
        category: StdlibCategory::Time,
        description: "Sleep for specified milliseconds",
        param_count: 1,
        return_type: "void",
        abi: SourceBuiltinAbi {
            args: A_INT,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("sleep","sleep",P_I32,R_NONE),
            capability: CAP_SLEEP,
            determinism: DeterminismClass::HostEffect,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "hash",
        category: StdlibCategory::Crypto,
        description: "SHA-256 hash of input (returns hex string)",
        param_count: 1,
        return_type: "string",
        abi: SourceBuiltinAbi {
            args: A_STR,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("hash","hash",P_I32,R_I32),
            capability: CAP_NONE,
            determinism: DeterminismClass::Deterministic,
            support: SupportStatus::LegacyCompatible,
        },
    },
    StdlibFunction {
        name: "keccak",
        category: StdlibCategory::Crypto,
        description: "Keccak-256 hash (Ethereum-compatible)",
        param_count: 1,
        return_type: "string",
        abi: SourceBuiltinAbi {
            args: A_STR,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("keccak","keccak",P_I32,R_I32),
            capability: CAP_NONE,
            determinism: DeterminismClass::ApproximateAlgorithm,
            support: SupportStatus::ApproximateUnsafe,
        },
    },
    StdlibFunction {
        name: "sha256",
        category: StdlibCategory::Crypto,
        description: "SHA-256 hash (returns hex string)",
        param_count: 1,
        return_type: "string",
        abi: SourceBuiltinAbi {
            args: A_STR,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("sha256","sha256",P_I32,R_I32),
            capability: CAP_NONE,
            determinism: DeterminismClass::Deterministic,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "ai.generate",
        category: StdlibCategory::AI,
        description: "Generate text using an AI model",
        param_count: 1,
        return_type: "string",
        abi: SourceBuiltinAbi {
            args: A_STR,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("ai_generate","ai_generate",P_I32,R_I32),
            capability: CAP_AI,
            determinism: DeterminismClass::ModeDependent,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "ai.embed",
        category: StdlibCategory::AI,
        description: "Generate embedding vector for text",
        param_count: 1,
        return_type: "string",
        abi: SourceBuiltinAbi {
            args: A_STR,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("ai_embed","ai_embed",P_I32,R_I32),
            capability: CAP_AI,
            determinism: DeterminismClass::ModeDependent,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "ai.classify",
        category: StdlibCategory::AI,
        description: "Classify text into categories",
        param_count: 1,
        return_type: "string",
        abi: SourceBuiltinAbi {
            args: A_STR,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("ai_classify","ai_classify",P_I32,R_I32),
            capability: CAP_AI,
            determinism: DeterminismClass::ModeDependent,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "fs.read",
        category: StdlibCategory::FileSystem,
        description: "Read file contents as string",
        param_count: 1,
        return_type: "string",
        abi: SourceBuiltinAbi {
            args: A_STR,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("fs_read","fs_read",P_I32,R_I32),
            capability: CAP_FS_READ,
            determinism: DeterminismClass::HostEffect,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "fs.write",
        category: StdlibCategory::FileSystem,
        description: "Write string content to file",
        param_count: 2,
        return_type: "int",
        abi: SourceBuiltinAbi {
            args: A_STR_STR,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("fs_write","fs_write",P_I32_I32,R_I32),
            capability: CAP_FS_WRITE,
            determinism: DeterminismClass::HostEffect,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "fs.delete",
        category: StdlibCategory::FileSystem,
        description: "Delete a file",
        param_count: 1,
        return_type: "int",
        abi: SourceBuiltinAbi {
            args: A_STR,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("fs_delete","fs_delete",P_I32,R_I32),
            capability: CAP_FS_DELETE,
            determinism: DeterminismClass::HostEffect,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "web3.wallet",
        category: StdlibCategory::Web3,
        description: "Get or generate a wallet address",
        param_count: 0,
        return_type: "string",
        abi: SourceBuiltinAbi {
            args: NO_ARGS,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("web3_wallet","web3_wallet",P_NONE,R_I32),
            capability: CAP_NONE,
            determinism: DeterminismClass::ModeDependent,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "web3.sign",
        category: StdlibCategory::Web3,
        description: "Sign a message with the active wallet",
        param_count: 1,
        return_type: "string",
        abi: SourceBuiltinAbi {
            args: A_STR,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("web3_sign","web3_sign",P_I32,R_I32),
            capability: CAP_WEB3_SIGN,
            determinism: DeterminismClass::ModeDependent,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "web3.verify",
        category: StdlibCategory::Web3,
        description: "Verify a signature (1 for valid, 0 for invalid)",
        param_count: 2,
        return_type: "int",
        abi: SourceBuiltinAbi {
            args: A_STR_STR,
            callability: SourceCallability::CompileTimeRejected { reason: "reserved/unimplemented: incompatible signature verification; compile-time rejected" },
            wasm_mapping: fixed("web3_verify","web3_verify",P_I32_I32,R_I32),
            capability: CAP_NONE,
            determinism: DeterminismClass::Deterministic,
            support: SupportStatus::Unsupported,
        },
    },
    StdlibFunction {
        name: "web3.keccak",
        category: StdlibCategory::Web3,
        description: "Keccak-256 hash (Ethereum standard)",
        param_count: 1,
        return_type: "string",
        abi: SourceBuiltinAbi {
            args: A_STR,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("web3_keccak","web3_keccak",P_I32,R_I32),
            capability: CAP_NONE,
            determinism: DeterminismClass::ApproximateAlgorithm,
            support: SupportStatus::ApproximateUnsafe,
        },
    },
    StdlibFunction {
        name: "web3.balance",
        category: StdlibCategory::Web3,
        description: "Get a wallet balance",
        param_count: 1,
        return_type: "int",
        abi: SourceBuiltinAbi {
            args: A_STR,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("web3_balance","web3_balance",P_I32,R_I32),
            capability: CAP_WEB3_BALANCE,
            determinism: DeterminismClass::HostEffect,
            support: SupportStatus::Supported,
        },
    },
    StdlibFunction {
        name: "web3.send",
        category: StdlibCategory::Web3,
        description: "Send a transaction",
        param_count: 1,
        return_type: "string",
        abi: SourceBuiltinAbi {
            args: A_STR,
            callability: SourceCallability::Callable,
            wasm_mapping: fixed("web3_send","web3_send",P_I32,R_I32),
            capability: CAP_WEB3_SEND,
            determinism: DeterminismClass::HostEffect,
            support: SupportStatus::Supported,
        },
    },
];

/// Generate human-readable documentation for stdlib
pub fn generate_docs() -> String {
    let mut docs = String::new();

    docs.push_str("# ASTRIXA Standard Library Reference\n\n");
    docs.push_str("Built-in functions available in all ASTRIXA programs.\n\n");

    for category in &[
        StdlibCategory::Core,
        StdlibCategory::Math,
        StdlibCategory::Time,
        StdlibCategory::Crypto,
        StdlibCategory::AI,
        StdlibCategory::FileSystem,
        StdlibCategory::Web3,
    ] {
        docs.push_str(&format!("## {:?} Functions\n\n", category));

        let funcs = get_by_category(category.clone());
        for func in funcs {
            docs.push_str(&format!("### `{}()`\n", func.name));
            docs.push_str(&format!("{}\n\n", func.description));
            docs.push_str(&format!("**Params:** {}\n", func.param_count));
            docs.push_str(&format!("**Returns:** `{}`\n\n", func.return_type));
        }
    }

    docs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_stdlib() {
        assert!(is_stdlib("print"));
        assert!(is_stdlib("time"));
        assert!(is_stdlib("hash"));
        assert!(!is_stdlib("custom_func"));
    }

    #[test]
    fn test_get_stdlib_info() {
        let info = get_stdlib_info("print").unwrap();
        assert_eq!(info.name, "print");
        assert_eq!(info.category, StdlibCategory::Core);
    }

    #[test]
    fn test_get_by_category() {
        let core_funcs = get_by_category(StdlibCategory::Core);
        assert!(core_funcs.len() >= 3);

        let math_funcs = get_by_category(StdlibCategory::Math);
        assert!(math_funcs.len() >= 3);
    }

    #[test]
    fn test_all_categories_covered() {
        // Ensure we have functions in all categories
        assert!(!get_by_category(StdlibCategory::Core).is_empty());
        assert!(!get_by_category(StdlibCategory::Math).is_empty());
        assert!(!get_by_category(StdlibCategory::Time).is_empty());
        assert!(!get_by_category(StdlibCategory::Crypto).is_empty());
    }

    #[test]
    fn every_specialised_builtin_is_in_the_registry() {
        // Lowering, codegen and the runtime all know about the AI, Web3 and
        // filesystem builtins, but the registry was missing the Web3 ones. The
        // type checker consults the registry to decide whether a call returns a
        // host string, so an unlisted builtin is typed as an integer and
        // printing it emits an address instead of the text.
        //
        // Checking each family against the registry keeps the two in step: a
        // builtin that becomes callable has to be described, and this fails
        // until it is.
        for name in [
            "ai.generate",
            "ai.embed",
            "ai.classify",
            "web3.wallet",
            "web3.sign",
            "web3.verify",
            "web3.keccak",
            "web3.balance",
            "web3.send",
            "fs.read",
            "fs.write",
            "fs.delete",
        ] {
            assert!(
                is_stdlib(name),
                "'{name}' is handled by lowering and codegen but missing from STDLIB_FUNCTIONS"
            );
        }
    }

    #[test]
    fn string_returning_builtins_are_the_ones_that_hand_back_a_pointer() {
        // Sanity check on the field the type checker keys off: these builtins
        // write into host memory and return its address, so they must be typed
        // as returning a host string. `fs.write` returns a status code and
        // `web3.balance` a number, so they must not be.
        for name in [
            "ai.generate",
            "ai.embed",
            "ai.classify",
            "fs.read",
            "hash",
            "keccak",
            "sha256",
            "input",
            "web3.wallet",
            "web3.sign",
            "web3.keccak",
            "web3.send",
        ] {
            assert!(
                returns_host_string(name),
                "'{name}' returns a host string and should be typed as one"
            );
        }

        for name in [
            "print",
            "println",
            "len",
            "abs",
            "fs.write",
            "web3.balance",
            "web3.verify",
        ] {
            assert!(
                !returns_host_string(name),
                "'{name}' does not return a host string"
            );
        }
    }

    #[test]
    fn a_user_function_is_not_a_builtin_that_returns_text() {
        // The registry is the only source here, so an unlisted name - which is
        // what every user-defined function looks like - must not match.
        //
        // The name changed when `Type::HostString` went away in RFC 0009. What is
        // asserted did not: a user function returning text is a *user* function
        // and is typed from its signature, not from this registry, and the two
        // views have to stay distinguishable or lowering would ask the registry
        // about a name it has never heard of.
        assert!(!returns_host_string("analyze_reason"));
        assert!(!returns_host_string("should_approve"));
        assert!(!returns_host_string(""));
    }

    #[test]
    fn every_string_builtin_is_typed_as_a_string() {
        // `builtin_return_type` is the view of the registry that the type checker
        // uses, and it maps every `return_type: "string"` entry to `Type::String`.
        // `returns_host_string` has to agree with it for every entry, or one of the
        // two would be reasoning from a different idea of which builtins return
        // text.
        for f in STDLIB_FUNCTIONS {
            let declared = f.return_type == "string";
            assert_eq!(
                returns_host_string(f.name),
                declared,
                "returns_host_string disagrees with return_type for '{}'",
                f.name
            );
            assert_eq!(
                builtin_return_type(f.name) == crate::types::Type::String,
                declared,
                "builtin_return_type disagrees with return_type for '{}'",
                f.name
            );
        }
    }

    #[test]
    fn int_builtins_are_typed_as_int_and_user_functions_as_unknown() {
        // The type checker has to tell `print(abs(x))` - one number - apart from
        // `print(s)` - one pointer - or it picks the wrong import. An unknown name
        // is a user function and is resolved from its signature instead, so it must
        // not be guessed at here.
        assert_eq!(builtin_return_type("abs"), crate::types::Type::Int);
        assert_eq!(builtin_return_type("len"), crate::types::Type::Int);
        assert_eq!(builtin_return_type("web3.balance"), crate::types::Type::Int);
        assert_eq!(builtin_return_type("web3.verify"), crate::types::Type::Int);
        assert_eq!(
            builtin_return_type("ai.generate"),
            crate::types::Type::String
        );
        assert_eq!(builtin_return_type("fs.read"), crate::types::Type::String);
        assert_eq!(
            builtin_return_type("analyze_reason"),
            crate::types::Type::Unknown
        );
        assert_eq!(builtin_return_type("nope"), crate::types::Type::Unknown);
    }

    #[test]
    fn source_builtin_metadata_is_present_and_consistent_for_all_43() {
        assert_eq!(STDLIB_FUNCTIONS.len(), 43);
        validate_metadata_consistency().unwrap();

        // Existing source arity/return types remain unchanged (spot-check full set by invariant).
        for f in STDLIB_FUNCTIONS {
            assert_eq!(f.abi.args.len(), f.param_count, "{}", f.name);
            match f.return_type {
                "int" | "string" | "bool" | "void" => {}
                other => panic!("{} unexpected return type {}", f.name, other),
            }
        }
    }

    #[test]
    fn web3_verify_is_registry_present_but_not_source_callable() {
        let f = get_stdlib_info("web3.verify").expect("web3.verify in registry");
        assert_eq!(f.param_count, 2);
        assert_eq!(f.return_type, "int");
        assert!(!is_source_callable("web3.verify"));
        assert!(matches!(
            f.abi.callability,
            SourceCallability::CompileTimeRejected { .. }
        ));
        // Codegen mapping remains known for parity/legacy shape, but not source-reachable.
        let k = known_codegen_import("web3.verify").expect("known codegen mapping");
        assert!(!k.source_reachable);
        assert_eq!(k.decl.params.len(), 2);
        assert_eq!(k.decl.results.len(), 1);
        assert!(uncallable_builtin("web3.verify").is_some());
    }

    #[test]
    fn string_eq_is_internal_import_not_source_builtin() {
        assert!(!is_stdlib("string_eq"));
        assert!(get_stdlib_info("string_eq").is_none());
        let internal = internal_import("string_eq").expect("internal string_eq");
        assert_eq!(internal.import.params.len(), 2);
        assert_eq!(internal.import.results.len(), 1);
        let k = known_codegen_import("string_eq").expect("known codegen import");
        assert!(!k.source_reachable);
    }

    #[test]
    fn runtime_observed_imports_are_not_promoted_to_source_builtins() {
        for obs in OBSERVED_RUNTIME_IMPORTS {
            assert!(
                !is_stdlib(obs.symbol),
                "runtime-only symbol promoted: {}",
                obs.symbol
            );
            assert!(
                get_stdlib_info(obs.symbol).is_none(),
                "runtime-only symbol promoted: {}",
                obs.symbol
            );
        }
        // explicit contract-runner names
        for name in [
            "ai_ask",
            "web3_get_balance",
            "web3_transfer",
            "web3_call",
            "web3_gas_price",
        ] {
            assert!(!is_stdlib(name));
        }
    }

    #[test]
    fn known_codegen_imports_match_canonical_fixed_and_variant_mappings() {
        // Every fixed/variant source mapping has a known codegen import with identical WAT shape.
        for f in STDLIB_FUNCTIONS {
            match &f.abi.wasm_mapping {
                WasmImportMapping::Fixed(FixedImport { import }) => {
                    // Lookup by IR/codegen symbol name (dotted for namespaced builtins).
                    let symbol = f.name;
                    let k = known_codegen_import(symbol)
                        .or_else(|| known_codegen_import(import.name))
                        .unwrap_or_else(|| panic!("missing known codegen import for {}", f.name));
                    assert_eq!(k.decl, *import, "decl drift for {}", f.name);
                    assert_eq!(
                        k.source_reachable,
                        is_source_callable(f.name),
                        "reachability drift for {}",
                        f.name
                    );
                }
                WasmImportMapping::Variants(v) => {
                    for vv in v.variants {
                        let k = known_codegen_import(vv.symbol)
                            .unwrap_or_else(|| panic!("missing known variant {}", vv.symbol));
                        assert_eq!(k.decl, vv.import, "variant decl drift for {}", vv.symbol);
                        assert!(k.source_reachable);
                    }
                }
                WasmImportMapping::NoDirectImport(_) => {}
            }
        }
        // Internal imports are known to codegen but not source-reachable.
        for i in INTERNAL_IMPORTS {
            let k = known_codegen_import(i.symbol).unwrap();
            assert_eq!(k.decl, i.import);
            assert!(!k.source_reachable);
        }
    }

    #[test]
    fn format_wasm_import_preserves_current_shape() {
        let decl = WasmImportDecl {
            module: "env",
            name: "web3_verify",
            wasm_func_name: "web3_verify",
            params: &[WasmVal::I32, WasmVal::I32],
            results: &[WasmVal::I32],
        };
        assert_eq!(
            format_wasm_import(&decl),
            "  (import \"env\" \"web3_verify\" (func $web3_verify (param i32 i32) (result i32)))\n"
        );
        let s = WasmImportDecl {
            module: "env",
            name: "string_eq",
            wasm_func_name: "string_eq",
            params: &[WasmVal::I32, WasmVal::I32],
            results: &[WasmVal::I32],
        };
        assert_eq!(
            format_wasm_import(&s),
            "  (import \"env\" \"string_eq\" (func $string_eq (param i32 i32) (result i32)))\n"
        );
    }

    #[test]
    fn known_codegen_import_decls_render_exact_legacy_wat_shapes() {
        // Locks import name/signature parity for all symbols codegen knows about.
        let expected = [
            ("print_text", "  (import \"env\" \"print_text\" (func $print_text (param i32)))\n"),
            ("println_text", "  (import \"env\" \"println_text\" (func $println_text (param i32)))\n"),
            ("print_int", "  (import \"env\" \"print_int\" (func $print_int (param i32)))\n"),
            ("println_int", "  (import \"env\" \"println_int\" (func $println_int (param i32)))\n"),
            ("input", "  (import \"env\" \"input\" (func $input (result i32)))\n"),
            ("len", "  (import \"env\" \"len\" (func $len (param i32) (result i32)))\n"),
            ("string_eq", "  (import \"env\" \"string_eq\" (func $string_eq (param i32 i32) (result i32)))\n"),
            ("exit", "  (import \"env\" \"exit\" (func $exit (param i32)))\n"),
            ("panic", "  (import \"env\" \"panic\" (func $panic (param i32)))\n"),
            ("emit", "  (import \"env\" \"emit\" (func $emit (param i32)))\n"),
            ("storage_get", "  (import \"env\" \"storage_get\" (func $storage_get (param i32) (result i32)))\n"),
            ("storage_set", "  (import \"env\" \"storage_set\" (func $storage_set (param i32 i32)))\n"),
            ("storage_map_get", "  (import \"env\" \"storage_map_get\" (func $storage_map_get (param i32 i32) (result i32)))\n"),
            ("storage_map_set", "  (import \"env\" \"storage_map_set\" (func $storage_map_set (param i32 i32 i32)))\n"),
            ("gas_left", "  (import \"env\" \"gas_left\" (func $gas_left (result i32)))\n"),
            ("gas_charge", "  (import \"env\" \"gas_charge\" (func $gas_charge (param i32)))\n"),
            ("abs", "  (import \"env\" \"abs\" (func $abs (param i32) (result i32)))\n"),
            ("pow", "  (import \"env\" \"pow\" (func $pow (param i32 i32) (result i32)))\n"),
            ("sqrt", "  (import \"env\" \"sqrt\" (func $sqrt (param i32) (result i32)))\n"),
            ("min", "  (import \"env\" \"min\" (func $min (param i32 i32) (result i32)))\n"),
            ("max", "  (import \"env\" \"max\" (func $max (param i32 i32) (result i32)))\n"),
            ("rand", "  (import \"env\" \"rand\" (func $rand (param i32) (result i32)))\n"),
            ("time", "  (import \"env\" \"time\" (func $time (result i32)))\n"),
            ("sleep", "  (import \"env\" \"sleep\" (func $sleep (param i32)))\n"),
            ("hash", "  (import \"env\" \"hash\" (func $hash (param i32) (result i32)))\n"),
            ("keccak", "  (import \"env\" \"keccak\" (func $keccak (param i32) (result i32)))\n"),
            ("sha256", "  (import \"env\" \"sha256\" (func $sha256 (param i32) (result i32)))\n"),
            ("ai.generate", "  (import \"env\" \"ai_generate\" (func $ai_generate (param i32) (result i32)))\n"),
            ("ai.embed", "  (import \"env\" \"ai_embed\" (func $ai_embed (param i32) (result i32)))\n"),
            ("ai.classify", "  (import \"env\" \"ai_classify\" (func $ai_classify (param i32) (result i32)))\n"),
            ("web3.wallet", "  (import \"env\" \"web3_wallet\" (func $web3_wallet (result i32)))\n"),
            ("web3.sign", "  (import \"env\" \"web3_sign\" (func $web3_sign (param i32) (result i32)))\n"),
            ("web3.verify", "  (import \"env\" \"web3_verify\" (func $web3_verify (param i32 i32) (result i32)))\n"),
            ("web3.keccak", "  (import \"env\" \"web3_keccak\" (func $web3_keccak (param i32) (result i32)))\n"),
            ("web3.balance", "  (import \"env\" \"web3_balance\" (func $web3_balance (param i32) (result i32)))\n"),
            ("web3.send", "  (import \"env\" \"web3_send\" (func $web3_send (param i32) (result i32)))\n"),
            ("fs.read", "  (import \"env\" \"fs_read\" (func $fs_read (param i32) (result i32)))\n"),
            ("fs.write", "  (import \"env\" \"fs_write\" (func $fs_write (param i32 i32) (result i32)))\n"),
            ("fs.delete", "  (import \"env\" \"fs_delete\" (func $fs_delete (param i32) (result i32)))\n"),
        ];
        assert_eq!(
            expected.len(),
            KNOWN_CODEGEN_IMPORTS.len(),
            "known import set size changed"
        );
        for (sym, wat) in expected {
            let k = known_codegen_import(sym).unwrap_or_else(|| panic!("missing {sym}"));
            assert_eq!(format_wasm_import(&k.decl), wat, "WAT drift for {sym}");
        }
    }
}
