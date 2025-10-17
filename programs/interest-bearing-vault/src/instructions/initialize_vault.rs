use anchor_lang::prelude::*;
use anchor_lang::system_program::{create_account, CreateAccount};
use anchor_spl::{
    associated_token::AssociatedToken,
    token_2022::Token2022,
    // token_interface::{Mint, TokenAccount},
};
use spl_tlv_account_resolution::{account::ExtraAccountMeta, state::ExtraAccountMetaList};
use spl_token_2022::{
    extension::ExtensionType,
    // instruction::AuthorityType,
    state::Mint as MintState,
};
use std::str::FromStr;

use crate::constants::*;
use crate::errors::VaultError;
use crate::state::VaultRegistry;

pub fn handler(
    ctx: Context<InitializeVault>,
    initial_interest_rate: i16,
    merkle_root: [u8; 32],
) -> Result<()> {
    let clock = Clock::get()?;

    // Validate interest rate
    require!(
        initial_interest_rate >= MIN_INTEREST_RATE_BPS
            && initial_interest_rate <= MAX_INTEREST_RATE_BPS,
        VaultError::InvalidInterestRate
    );

    // Initialize VaultRegistry
    let vault_registry = &mut ctx.accounts.vault_registry;
    vault_registry.admin = ctx.accounts.admin.key();
    vault_registry.mint = ctx.accounts.mint.key();
    vault_registry.vault_token_account = ctx.accounts.vault_token_account.key();
    vault_registry.total_deposits = 0;
    vault_registry.interest_rate_bps = initial_interest_rate;
    vault_registry.merkle_root = merkle_root;
    vault_registry.bump = ctx.bumps.vault_registry;
    vault_registry.created_at = clock.unix_timestamp;
    vault_registry.last_rate_update = clock.unix_timestamp;

    // Calculate rent and space for mint with extensions
    let extension_types = vec![
        ExtensionType::InterestBearingConfig,
        ExtensionType::TransferHook,
        ExtensionType::PermanentDelegate, // Additional extension
    ];

    let space = ExtensionType::try_calculate_account_len::<MintState>(&extension_types)?;
    let rent = Rent::get()?.minimum_balance(space);

    // Create mint account
    create_account(
        CpiContext::new(
            ctx.accounts.system_program.to_account_info(),
            CreateAccount {
                from: ctx.accounts.admin.to_account_info(),
                to: ctx.accounts.mint.to_account_info(),
            },
        ),
        rent,
        space as u64,
        &spl_token_2022::ID,
    )?;

    // Initialize mint with extensions

    // Initialize Interest Bearing Config
    let init_interest_config_ix =
        spl_token_2022::extension::interest_bearing_mint::instruction::initialize(
            &spl_token_2022::ID,
            &ctx.accounts.mint.key(),
            Some(ctx.accounts.vault_registry.key()),
            initial_interest_rate,
        )?;

    anchor_lang::solana_program::program::invoke(
        &init_interest_config_ix,
        &[
            ctx.accounts.mint.to_account_info(),
            ctx.accounts.vault_registry.to_account_info(),
        ],
    )?;

    // Initialize Transfer Hook - points to separate transfer-hook program
    // Program ID: FcXXuQrBabmiqgJN8h3BpfQc4Rscz6fnZKakeEa6kVxB
    let transfer_hook_program_id = Pubkey::from_str("FcXXuQrBabmiqgJN8h3BpfQc4Rscz6fnZKakeEa6kVxB")
        .map_err(|_| VaultError::InvalidVaultTokenAccount)?;
    let init_transfer_hook_ix = spl_token_2022::extension::transfer_hook::instruction::initialize(
        &spl_token_2022::ID,
        &ctx.accounts.mint.key(),
        Some(ctx.accounts.vault_registry.key()),
        Some(transfer_hook_program_id),
    )?;

    anchor_lang::solana_program::program::invoke(
        &init_transfer_hook_ix,
        &[
            ctx.accounts.mint.to_account_info(),
            ctx.accounts.vault_registry.to_account_info(),
        ],
    )?;

    // Initialize Permanent Delegate
    let init_permanent_delegate_ix = spl_token_2022::instruction::initialize_permanent_delegate(
        &spl_token_2022::ID,
        &ctx.accounts.mint.key(),
        &ctx.accounts.vault_registry.key(),
    )?;

    anchor_lang::solana_program::program::invoke(
        &init_permanent_delegate_ix,
        &[
            ctx.accounts.mint.to_account_info(),
            ctx.accounts.vault_registry.to_account_info(),
        ],
    )?;

    // Initialize the mint itself
    let init_mint_ix = spl_token_2022::instruction::initialize_mint2(
        &spl_token_2022::ID,
        &ctx.accounts.mint.key(),
        &ctx.accounts.vault_registry.key(),
        None,
        9, // 9 decimals
    )?;

    anchor_lang::solana_program::program::invoke(
        &init_mint_ix,
        &[ctx.accounts.mint.to_account_info()],
    )?;

    // Create vault token account
    let create_ata_accounts = anchor_spl::associated_token::Create {
        payer: ctx.accounts.admin.to_account_info(),
        associated_token: ctx.accounts.vault_token_account.to_account_info(),
        authority: ctx.accounts.vault_registry.to_account_info(),
        mint: ctx.accounts.mint.to_account_info(),
        system_program: ctx.accounts.system_program.to_account_info(),
        token_program: ctx.accounts.token_program.to_account_info(),
    };

    anchor_spl::associated_token::create(CpiContext::new(
        ctx.accounts.associated_token_program.to_account_info(),
        create_ata_accounts,
    ))?;

    // Initialize ExtraAccountMetaList for transfer hook
    // This list tells Token-2022 which extra accounts to pass to the transfer hook
    // The VaultRegistry account is needed by the transfer-hook program
    let vault_registry_pubkey: spl_tlv_account_resolution::solana_pubkey::Pubkey =
        ctx.accounts.vault_registry.key().to_bytes().into();

    let extra_metas = vec![
        // VaultRegistry PDA from this program (read-only by transfer-hook)
        ExtraAccountMeta::new_with_pubkey(&vault_registry_pubkey, false, false)
            .map_err(|_| VaultError::InvalidVaultTokenAccount)?,
    ];

    let extra_meta_list_size = ExtraAccountMetaList::size_of(extra_metas.len())
        .map_err(|_| VaultError::ArithmeticOverflow)?;
    let extra_meta_list_rent = Rent::get()?.minimum_balance(extra_meta_list_size);

    // Create extra account meta list account (owned by this vault program)
    // Use invoke_signed because extra_account_meta_list is a PDA
    let create_account_ix = anchor_lang::solana_program::system_instruction::create_account(
        &ctx.accounts.admin.key(),
        &ctx.accounts.extra_account_meta_list.key(),
        extra_meta_list_rent,
        extra_meta_list_size as u64,
        &crate::ID, // Owned by vault program so we can write to it
    );

    let mint_key = ctx.accounts.mint.key();
    let extra_metas_seeds = &[
        EXTRA_ACCOUNT_METAS_SEED,
        mint_key.as_ref(),
        &[ctx.bumps.extra_account_meta_list],
    ];

    anchor_lang::solana_program::program::invoke_signed(
        &create_account_ix,
        &[
            ctx.accounts.admin.to_account_info(),
            ctx.accounts.extra_account_meta_list.to_account_info(),
            ctx.accounts.system_program.to_account_info(),
        ],
        &[extra_metas_seeds],
    )?;

    // Initialize extra account meta list
    let extra_account_meta_list_data =
        &mut ctx.accounts.extra_account_meta_list.try_borrow_mut_data()?;
    ExtraAccountMetaList::init::<spl_transfer_hook_interface::instruction::ExecuteInstruction>(
        extra_account_meta_list_data,
        &extra_metas,
    )
    .map_err(|_| VaultError::InvalidVaultTokenAccount)?;

    msg!("Vault initialized successfully");
    msg!("Mint: {}", ctx.accounts.mint.key());
    msg!(
        "Vault Token Account: {}",
        ctx.accounts.vault_token_account.key()
    );
    msg!("Interest Rate: {} bps", initial_interest_rate);

    Ok(())
}

#[derive(Accounts)]
pub struct InitializeVault<'info> {
    #[account(mut)]
    pub admin: Signer<'info>,

    #[account(
        init,
        payer = admin,
        space = VaultRegistry::LEN,
        seeds = [VAULT_SEED],
        bump
    )]
    pub vault_registry: Account<'info, VaultRegistry>,

    /// CHECK: Mint account will be initialized with Token-2022 extensions
    #[account(mut)]
    pub mint: Signer<'info>,

    /// CHECK: Will be created as ATA
    #[account(mut)]
    pub vault_token_account: UncheckedAccount<'info>,

    /// CHECK: ExtraAccountMetaList PDA for transfer hook
    #[account(
        mut,
        seeds = [
            EXTRA_ACCOUNT_METAS_SEED,
            mint.key().as_ref()
        ],
        bump
    )]
    pub extra_account_meta_list: UncheckedAccount<'info>,

    pub token_program: Program<'info, Token2022>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub system_program: Program<'info, System>,
}
