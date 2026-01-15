pub mod evidence;
pub mod engine;
pub mod pattern;
pub mod patterns;

pub use engine::{ClassificationEngine, ClassificationResult};
pub use evidence::Evidence;
pub use pattern::{Classification, PatternMatcher};
pub use patterns::{
    FlashLoanMatcher, IncomingTransferMatcher, LendingRepayMatcher, LiquidationMatcher,
    MintBurnMatcher, NftMintMatcher, NftTransferMatcher, OutgoingTransferMatcher,
    SimpleTransferMatcher, SwapMatcher, VaultDepositMatcher, VaultWithdrawalMatcher,
};
