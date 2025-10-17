use anchor_lang::prelude::*;

/// VaultRegistry from the main interest-bearing-vault program
/// This is a read-only reference - we don't own this account
#[account]
pub struct VaultRegistry {
    pub admin: Pubkey,
    pub mint: Pubkey,
    pub vault_token_account: Pubkey,
    pub total_deposits: u64,
    pub interest_rate_bps: i16,
    pub merkle_root: [u8; 32],
    pub bump: u8,
    pub created_at: i64,
    pub last_rate_update: i64,
}
