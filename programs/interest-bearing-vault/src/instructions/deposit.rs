use anchor_lang::prelude::*;
use anchor_spl::{
    associated_token::AssociatedToken,
    token_2022::Token2022,
};

use crate::constants::VAULT_SEED;
use crate::errors::VaultError;
use crate::state::VaultRegistry;
use crate::utils::{create_merkle_leaf, verify_merkle_proof};

pub fn handler(
    ctx: Context<Deposit>,
    amount: u64,
    merkle_proof: Vec<[u8; 32]>,
    max_amount: u64,
) -> Result<()> {
    require!(amount > 0, VaultError::ZeroAmount);

    let user = ctx.accounts.user.key();

    // Verify user is whitelisted and amount is within limit
    let leaf = create_merkle_leaf(&user, max_amount);
    verify_merkle_proof(leaf, &merkle_proof, ctx.accounts.vault_registry.merkle_root)?;

    // Check deposit amount doesn't exceed whitelist limit
    require!(amount <= max_amount, VaultError::ExceedsWhitelistLimit);

    // Create token account if it doesn't exist (using ATA)
    let expected_ata = anchor_spl::associated_token::get_associated_token_address_with_program_id(
        &user,
        &ctx.accounts.mint.key(),
        &spl_token_2022::ID,
    );
    require!(
        ctx.accounts.user_token_account.key() == expected_ata,
        VaultError::InvalidVaultTokenAccount
    );

    // Get current user balance from token account
    // Parse the token account data to get the amount
    let user_token_data = ctx.accounts.user_token_account.try_borrow_data()?;
    let current_balance = if user_token_data.len() >= 72 {
        let balance = u64::from_le_bytes(user_token_data[64..72].try_into().unwrap());
        drop(user_token_data); // Drop borrow before proceeding
        balance
    } else {
        // Account doesn't exist - need to create it
        drop(user_token_data); // Drop borrow before CPI
        let create_ata_accounts = anchor_spl::associated_token::Create {
            payer: ctx.accounts.user.to_account_info(),
            associated_token: ctx.accounts.user_token_account.to_account_info(),
            authority: ctx.accounts.user.to_account_info(),
            mint: ctx.accounts.mint.to_account_info(),
            system_program: ctx.accounts.system_program.to_account_info(),
            token_program: ctx.accounts.token_program.to_account_info(),
        };

        anchor_spl::associated_token::create(CpiContext::new(
            ctx.accounts.associated_token_program.to_account_info(),
            create_ata_accounts,
        ))?;
        0
    };

    // Check that total balance after deposit doesn't exceed max_amount
    let new_balance = current_balance
        .checked_add(amount)
        .ok_or(VaultError::ArithmeticOverflow)?;

    require!(new_balance <= max_amount, VaultError::ExceedsWhitelistLimit);

    // Mint tokens to user using raw CPI
    let vault_bump = ctx.accounts.vault_registry.bump;
    let vault_seeds = &[VAULT_SEED, &[vault_bump]];

    let mint_to_ix = spl_token_2022::instruction::mint_to(
        &spl_token_2022::ID,
        &ctx.accounts.mint.key(),
        &ctx.accounts.user_token_account.key(),
        &ctx.accounts.vault_registry.key(),
        &[],
        amount,
    )?;

    anchor_lang::solana_program::program::invoke_signed(
        &mint_to_ix,
        &[
            ctx.accounts.mint.to_account_info(),
            ctx.accounts.user_token_account.to_account_info(),
            ctx.accounts.vault_registry.to_account_info(),
        ],
        &[vault_seeds],
    )?;

    // Update total deposits
    ctx.accounts.vault_registry.total_deposits = ctx
        .accounts
        .vault_registry
        .total_deposits
        .checked_add(amount)
        .ok_or(VaultError::ArithmeticOverflow)?;

    msg!("Deposit successful");
    msg!("User: {}", user);
    msg!("Amount: {}", amount);
    msg!(
        "New total deposits: {}",
        ctx.accounts.vault_registry.total_deposits
    );

    Ok(())
}

#[derive(Accounts)]
pub struct Deposit<'info> {
    #[account(mut)]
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

    /// CHECK: Token account created/validated - manually derive ATA
    #[account(mut)]
    pub user_token_account: UncheckedAccount<'info>,

    pub token_program: Program<'info, Token2022>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub system_program: Program<'info, System>,
}
