use anchor_lang::prelude::*;

/// Seed for VaultRegistry PDA
#[constant]
pub const VAULT_SEED: &[u8] = b"vault";

/// Seed for ExtraAccountMetaList PDA
#[constant]
pub const EXTRA_ACCOUNT_METAS_SEED: &[u8] = b"extra-account-metas";

/// Maximum interest rate in basis points (100% = 10000 bps)
pub const MAX_INTEREST_RATE_BPS: i16 = 10000;

/// Minimum interest rate in basis points (-10% = -1000 bps)
pub const MIN_INTEREST_RATE_BPS: i16 = -1000;

/// Maximum merkle proof depth (allows 2^32 whitelist entries)
pub const MAX_PROOF_DEPTH: usize = 32;
