use anchor_lang::prelude::*;
use anchor_spl::token_2022::Token2022;

use crate::constants::*;
use crate::errors::VaultError;
use crate::state::VaultRegistry;

pub fn handler(ctx: Context<UpdateInterestRate>, new_rate: i16) -> Result<()> {
    // Validate interest rate
    require!(
        new_rate >= MIN_INTEREST_RATE_BPS && new_rate <= MAX_INTEREST_RATE_BPS,
        VaultError::InvalidInterestRate
    );

    let clock = Clock::get()?;

    // Update interest rate via CPI to Token-2022
    let vault_bump = ctx.accounts.vault_registry.bump;
    let vault_seeds = &[VAULT_SEED, &[vault_bump]];
    let vault_signer = &[&vault_seeds[..]];

    let mint_key = ctx.accounts.mint.key();
    let vault_registry_key = ctx.accounts.vault_registry.key();

    let update_rate_ix = spl_token_2022::extension::interest_bearing_mint::instruction::update_rate(
        &spl_token_2022::ID,
        &mint_key,
        &vault_registry_key,
        &[],
        new_rate,
    )?;

    anchor_lang::solana_program::program::invoke_signed(
        &update_rate_ix,
        &[
            ctx.accounts.mint.to_account_info(),
            ctx.accounts.vault_registry.to_account_info(),
        ],
        vault_signer,
    )?;

    // Update vault registry
    ctx.accounts.vault_registry.interest_rate_bps = new_rate;
    ctx.accounts.vault_registry.last_rate_update = clock.unix_timestamp;

    msg!("Interest rate updated successfully");
    msg!("New rate: {} bps", new_rate);
    msg!("Updated at: {}", clock.unix_timestamp);

    Ok(())
}

#[derive(Accounts)]
pub struct UpdateInterestRate<'info> {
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

    /// CHECK: Mint account validated against vault_registry
    #[account(
        mut,
        constraint = *mint.key == vault_registry.mint @ VaultError::InvalidVaultTokenAccount
    )]
    pub mint: UncheckedAccount<'info>,

    pub token_program: Program<'info, Token2022>,
}
