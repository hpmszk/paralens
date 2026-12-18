use std::cmp::Ordering;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProtocolHints {
    inner: Vec<ProtocolHint>,
}

impl ProtocolHints {
    pub(crate) fn new(hints: Vec<ProtocolHint>) -> Self {
        Self { inner: hints }
    }

    pub fn for_cosmetic_tags<A: CosmeticTagAccess>(&self, _access: A) -> &[ProtocolHint] {
        &self.inner
    }
}

pub trait CosmeticTagAccess: private::Sealed {}

impl CosmeticTagAccess for crate::profile::CosmeticTagReader {}

mod private {
    pub trait Sealed {}

    impl Sealed for crate::profile::CosmeticTagReader {}
}

#[derive(Debug, Clone)]
pub struct ProtocolHint {
    pub kind: ProtocolKind,
    pub confidence: f32,
    pub source: HintSource,
}

impl PartialEq for ProtocolHint {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.confidence.to_bits() == other.confidence.to_bits()
            && self.source == other.source
    }
}

impl Eq for ProtocolHint {}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProtocolKind {
    UniswapV2,
    UniswapV3,
    UniswapV4,
    CurveStableSwap,
    BalancerV2,
    AaveV2,
    AaveV3,
    CompoundV2,
    MorphoBlue,
    MakerDss,
    Erc4337EntryPoint,
    UnknownFingerprinted { fingerprint_id: u32 },
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum HintSource {
    StaticRegistry { registry_version: u32 },
    BytecodeFingerprint { similarity_score: u16 },
    EventSignatureRegistry { abi_id: u32 },
}

impl ProtocolKind {
    pub(crate) fn ordinal(&self) -> u16 {
        match self {
            Self::UniswapV2 => 0,
            Self::UniswapV3 => 1,
            Self::UniswapV4 => 12,
            Self::CurveStableSwap => 2,
            Self::BalancerV2 => 3,
            Self::AaveV2 => 4,
            Self::AaveV3 => 5,
            Self::CompoundV2 => 6,
            Self::MorphoBlue => 7,
            Self::MakerDss => 8,
            Self::Erc4337EntryPoint => 9,
            Self::UnknownFingerprinted { .. } => 10,
            Self::Unknown => 11,
        }
    }
}

impl HintSource {
    pub(crate) fn priority(&self) -> u8 {
        match self {
            Self::StaticRegistry { .. } => 0,
            Self::BytecodeFingerprint { .. } => 1,
            Self::EventSignatureRegistry { .. } => 2,
        }
    }
}

pub(crate) fn better_hint(candidate: &ProtocolHint, current: &ProtocolHint) -> bool {
    match candidate
        .confidence
        .partial_cmp(&current.confidence)
        .unwrap_or(Ordering::Equal)
    {
        Ordering::Greater => true,
        Ordering::Less => false,
        Ordering::Equal => candidate.source.priority() < current.source.priority(),
    }
}
