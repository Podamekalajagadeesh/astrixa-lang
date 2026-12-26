/// Explicit compiler ABI target selection.
///
/// ABI v0 is the default for all existing entrypoints/callers. ABI v1 is an
/// explicit, opt-in compiler target with a separate binary identity marker.
/// Target selection does not imply that a runtime accepts ABI v1 artifacts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AbiTarget {
    #[default]
    V0,
    V1,
}

impl AbiTarget {
    pub fn as_str(self) -> &'static str {
        match self {
            AbiTarget::V0 => "v0",
            AbiTarget::V1 => "v1",
        }
    }

    /// Whether this target enables the compiler's ABI v1 U64 typechecking and lowering path.
    /// Runtime acceptance of generated ABI v1 artifacts is a separate capability.
    pub fn supports_u64_vertical_slice(self) -> bool {
        matches!(self, AbiTarget::V1)
    }

    /// ABI v1 host imports are not emitted or accepted by the current runtimes.
    pub fn supports_abi_v1_imports(self) -> bool {
        false
    }

    /// Whether this target should receive the frozen ABI v1 marker when emitting
    /// a binary WASM artifact. Marker emission is only performed by the binary
    /// assembly path (not WAT text output).
    pub fn emits_abi_v1_marker(self) -> bool {
        matches!(self, AbiTarget::V1)
    }
}

/// Shared compile options for compiler entrypoints.
///
/// Defaults preserve existing ABI v0 behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CompileOptions {
    pub abi_target: AbiTarget,
}

impl CompileOptions {
    pub fn v0() -> Self {
        Self {
            abi_target: AbiTarget::V0,
        }
    }

    pub fn with_abi_target(abi_target: AbiTarget) -> Self {
        Self { abi_target }
    }
}

#[cfg(test)]
mod tests {
    use super::{AbiTarget, CompileOptions};

    #[test]
    fn existing_configuration_defaults_to_abi_v0() {
        assert_eq!(AbiTarget::default(), AbiTarget::V0);
        assert_eq!(CompileOptions::default(), CompileOptions::v0());
        assert_eq!(CompileOptions::default().abi_target, AbiTarget::V0);
    }

    #[test]
    fn explicit_target_selection_only_records_the_target() {
        assert_eq!(
            CompileOptions::with_abi_target(AbiTarget::V1).abi_target,
            AbiTarget::V1
        );
    }
}
