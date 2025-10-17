use anchor_lang::prelude::*;
use anchor_spl::token_2022::Token2022;

use crate::constants::VAULT_SEED;
use crate::errors::VaultError;
use crate::state::VaultRegistry;

pub fn handler(ctx: Context<Withdraw>, amount: u64) -> Result<()> {
    require!(amount > 0, VaultError::ZeroAmount);

    let vault_registry = &mut ctx.accounts.vault_registry;

    // Validate token account is correct ATA
    let expected_ata = anchor_spl::associated_token::get_associated_token_address_with_program_id(
        &ctx.accounts.user.key(),
        &ctx.accounts.mint.key(),
        &spl_token_2022::ID,
    );
    require!(
        ctx.accounts.user_token_account.key() == expected_ata,
        VaultError::InvalidVaultTokenAccount
    );

    // Get user token account balance
    let user_token_data = ctx.accounts.user_token_account.try_borrow_data()?;
    let user_balance = u64::from_le_bytes(user_token_data[64..72].try_into().unwrap());
    drop(user_token_data); // Drop borrow before CPI

    // Check user has sufficient balance
    require!(
        user_balance >= amount,
        VaultError::InsufficientBalance
    );

    // Burn tokens from user account using raw CPI
    let burn_ix = spl_token_2022::instruction::burn(
        &spl_token_2022::ID,
        &ctx.accounts.user_token_account.key(),
        &ctx.accounts.mint.key(),
        &ctx.accounts.user.key(),
        &[],
        amount,
    )?;

    anchor_lang::solana_program::program::invoke(
        &burn_ix,
        &[
            ctx.accounts.user_token_account.to_account_info(),
            ctx.accounts.mint.to_account_info(),
            ctx.accounts.user.to_account_info(),
        ],
    )?;

    // Update total deposits
    vault_registry.total_deposits = vault_registry
        .total_deposits
        .checked_sub(amount)
        .ok_or(VaultError::ArithmeticOverflow)?;

    msg!("Withdrawal successful");
    msg!("User: {}", ctx.accounts.user.key());
    msg!("Amount: {}", amount);
    msg!("New total deposits: {}", vault_registry.total_deposits);

    Ok(())
}

#[derive(Accounts)]
pub struct Withdraw<'info> {
    pub user: Signer<'info>,

    #[account(
        mut,
        seeds = [VAULT_SEED],
        bump = vault_registry.bump
    )]
    pub vault_registry: Account<'info, VaultRegistry>,

    /// CHECK: Mint account validated against vault_registry
    #[account(
        mut,
        constraint = *mint.key == vault_registry.mint @ VaultError::InvalidVaultTokenAccount
    )]
    pub mint: UncheckedAccount<'info>,

    /// CHECK: Token account - ATA validation in handler
    #[account(mut)]
    pub user_token_account: UncheckedAccount<'info>,

    pub token_program: Program<'info, Token2022>,
}
