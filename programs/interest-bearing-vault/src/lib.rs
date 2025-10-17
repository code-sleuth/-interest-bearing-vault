use anchor_lang::prelude::*;
// use anchor_spl::{
//     associated_token::AssociatedToken,
//     token_2022::Token2022,
//     token_interface::{Mint, TokenAccount},
// };

declare_id!("4mV62MVDqfbeNtVcjK9RwVqPPkBthGYVDDzFASLsSqjm");

pub mod constants;
pub mod errors;
pub mod instructions;
pub mod state;
pub mod utils;

#[cfg(test)]
mod tests;

use instructions::*;

#[program]
pub mod interest_bearing_vault {
    use super::*;

    /// Initialize the vault with Token-2022 mint and all extensions
    pub fn initialize_vault(
        ctx: Context<InitializeVault>,
        initial_interest_rate: i16,
        merkle_root: [u8; 32],
    ) -> Result<()> {
        instructions::initialize_vault::handler(ctx, initial_interest_rate, merkle_root)
    }

    /// Update the merkle root for whitelist changes
    pub fn update_whitelist_root(
        ctx: Context<UpdateWhitelistRoot>,
        new_merkle_root: [u8; 32],
    ) -> Result<()> {
        instructions::update_whitelist::handler(ctx, new_merkle_root)
    }

    /// Deposit tokens into the vault (mints new tokens)
    pub fn deposit(
        ctx: Context<Deposit>,
        amount: u64,
        merkle_proof: Vec<[u8; 32]>,
        max_amount: u64,
    ) -> Result<()> {
        instructions::deposit::handler(ctx, amount, merkle_proof, max_amount)
    }

    /// Withdraw tokens from the vault with accrued interest
    pub fn withdraw(ctx: Context<Withdraw>, amount: u64) -> Result<()> {
        instructions::withdraw::handler(ctx, amount)
    }

    /// Update the interest rate (admin only)
    pub fn update_interest_rate(ctx: Context<UpdateInterestRate>, new_rate: i16) -> Result<()> {
        instructions::update_interest_rate::handler(ctx, new_rate)
    }
}
