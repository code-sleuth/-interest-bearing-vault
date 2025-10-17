use anchor_lang::prelude::*;

/// VaultRegistry stores all vault metadata and configuration
#[account]
pub struct VaultRegistry {
    /// The admin authority who can update settings
    pub admin: Pubkey,

    /// The Token-2022 mint address
    pub mint: Pubkey,

    /// The vault's token account address
    pub vault_token_account: Pubkey,

    /// Total amount deposited (before interest)
    pub total_deposits: u64,

    /// Current interest rate in basis points (e.g., 500 = 5%)
    pub interest_rate_bps: i16,

    /// Merkle root for whitelist verification
    pub merkle_root: [u8; 32],

    /// Bump seed for PDA derivation
    pub bump: u8,

    /// Timestamp when vault was created
    pub created_at: i64,

    /// Last time interest rate was updated
    pub last_rate_update: i64,
}

impl VaultRegistry {
    /// Calculate space needed for VaultRegistry account
    pub const LEN: usize = 8 +  // discriminator
        32 +  // admin
        32 +  // mint
        32 +  // vault_token_account
        8 +   // total_deposits
        2 +   // interest_rate_bps
        32 +  // merkle_root
        1 +   // bump
        8 +   // created_at
        8;    // last_rate_update
}
