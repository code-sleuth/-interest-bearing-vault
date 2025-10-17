use anchor_lang::prelude::*;

#[error_code]
pub enum VaultError {
    #[msg("Invalid interest rate: must be between MIN_INTEREST_RATE_BPS and MAX_INTEREST_RATE_BPS")]
    InvalidInterestRate,

    #[msg("Invalid merkle proof: user is not whitelisted")]
    InvalidMerkleProof,

    #[msg("Deposit amount exceeds whitelist limit")]
    ExceedsWhitelistLimit,

    #[msg("Insufficient balance for withdrawal")]
    InsufficientBalance,

    #[msg("Unauthorized: only admin can perform this action")]
    Unauthorized,

    #[msg("Invalid transfer: user-to-user transfers are not allowed")]
    InvalidTransfer,

    #[msg("Arithmetic overflow")]
    ArithmeticOverflow,

    #[msg("Merkle proof too deep")]
    MerkleProofTooDeep,

    #[msg("Invalid vault token account")]
    InvalidVaultTokenAccount,

    #[msg("Cannot deposit zero amount")]
    ZeroAmount,
}
