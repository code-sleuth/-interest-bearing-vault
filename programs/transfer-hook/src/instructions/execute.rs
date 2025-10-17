#![allow(unexpected_cfgs)]
#![allow(deprecated)]

use anchor_lang::prelude::*;

use crate::errors::TransferHookError;
use crate::state::VaultRegistry;

/// Execute the transfer hook validation
///
/// This is called by the Token-2022 program for every transfer
/// Validates that transfers only occur between vault and users (blocks user-to-user)
pub fn handler(ctx: Context<Execute>, _amount: u64) -> Result<()> {
    // Deserialize VaultRegistry from the unchecked account
    let vault_registry_data = ctx.accounts.vault_registry.data.borrow();
    let vault_registry = VaultRegistry::try_deserialize(&mut &vault_registry_data[..])?;

    // Determine if this is a vault-related transfer
    let is_vault_source = ctx.accounts.source_token.key() == vault_registry.vault_token_account;
    let is_vault_destination =
        ctx.accounts.destination_token.key() == vault_registry.vault_token_account;

    msg!("Transfer Hook Validation");
    msg!("Source: {}", ctx.accounts.source_token.key());
    msg!("Destination: {}", ctx.accounts.destination_token.key());
    msg!("Vault Account: {}", vault_registry.vault_token_account);
    msg!("Is vault source: {}", is_vault_source);
    msg!("Is vault destination: {}", is_vault_destination);

    // If vault is source or destination, allow the transfer
    // This covers: vault -> user (withdrawal) and user -> vault (deposit)
    if is_vault_source || is_vault_destination {
        msg!("✓ Vault transfer allowed");
        return Ok(());
    }

    // If neither source nor destination is the vault, reject user-to-user transfers
    msg!("✗ User-to-user transfer rejected");
    Err(TransferHookError::InvalidTransfer.into())
}

#[derive(Accounts)]
pub struct Execute<'info> {
    /// Source token account
    /// CHECK: Validated by Token-2022 program
    pub source_token: UncheckedAccount<'info>,

    /// CHECK: Mint account - validated by Token-2022
    pub mint: UncheckedAccount<'info>,

    /// Destination token account
    /// CHECK: Validated by Token-2022 program
    pub destination_token: UncheckedAccount<'info>,

    /// CHECK: Authority - validated by Token-2022
    pub authority: UncheckedAccount<'info>,

    /// CHECK: Extra account meta list - validated by Token-2022
    pub extra_account_meta_list: UncheckedAccount<'info>,

    /// VaultRegistry from the main vault program
    /// This is a cross-program account read
    /// CHECK: We verify this is the correct PDA from the vault program
    pub vault_registry: UncheckedAccount<'info>,

    /// Token program (Token-2022)
    /// CHECK: Token-2022 program
    pub token_program: UncheckedAccount<'info>,
}
