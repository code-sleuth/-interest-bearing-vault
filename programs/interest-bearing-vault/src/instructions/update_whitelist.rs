use anchor_lang::prelude::*;

use crate::constants::VAULT_SEED;
use crate::errors::VaultError;
use crate::state::VaultRegistry;

pub fn handler(ctx: Context<UpdateWhitelistRoot>, new_merkle_root: [u8; 32]) -> Result<()> {
    let vault_registry = &mut ctx.accounts.vault_registry;
    let clock = Clock::get()?;

    // Update merkle root
    vault_registry.merkle_root = new_merkle_root;

    msg!("Whitelist merkle root updated");
    msg!("New root: {:?}", new_merkle_root);
    msg!("Updated at: {}", clock.unix_timestamp);

    Ok(())
}

#[derive(Accounts)]
pub struct UpdateWhitelistRoot<'info> {
    #[account(
        constraint = admin.key() == vault_registry.admin @ VaultError::Unauthorized
    )]
    pub admin: Signer<'info>,

    #[account(
        mut,
        seeds = [VAULT_SEED],
        bump = vault_registry.bump
    )]
    pub vault_registry: Account<'info, VaultRegistry>,
}
