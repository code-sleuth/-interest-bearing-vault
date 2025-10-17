#![cfg(test)]

use anchor_lang::prelude::*;

// Basic unit tests for the transfer-hook program

#[test]
fn test_vault_registry_deserialization() {
    use crate::state::VaultRegistry;

    // Test that we can deserialize VaultRegistry struct
    // This validates the state mirror matches the vault program's state

    let admin = Pubkey::new_unique();
    let mint = Pubkey::new_unique();
    let vault_token_account = Pubkey::new_unique();
    let merkle_root = [1u8; 32];

    // Create a mock VaultRegistry
    let vault_registry = VaultRegistry {
        admin,
        mint,
        vault_token_account,
        total_deposits: 1_000_000_000,
        interest_rate_bps: 500,
        merkle_root,
        bump: 255,
        created_at: 1234567890,
        last_rate_update: 1234567890,
    };

    // Serialize
    let mut data = Vec::new();
    vault_registry
        .try_serialize(&mut data)
        .expect("Failed to serialize");

    // Deserialize
    let deserialized =
        VaultRegistry::try_deserialize(&mut data.as_slice()).expect("Failed to deserialize");

    assert_eq!(deserialized.admin, admin);
    assert_eq!(deserialized.mint, mint);
    assert_eq!(deserialized.vault_token_account, vault_token_account);
    assert_eq!(deserialized.total_deposits, 1_000_000_000);
    assert_eq!(deserialized.interest_rate_bps, 500);
    assert_eq!(deserialized.merkle_root, merkle_root);

    println!("test_vault_registry_deserialization passed");
}

#[test]
fn test_vault_registry_structure() {
    use crate::state::VaultRegistry;

    // Verify VaultRegistry fields are accessible
    let admin = Pubkey::new_unique();
    let mint = Pubkey::new_unique();
    let vault_token_account = Pubkey::new_unique();
    let merkle_root = [42u8; 32];

    let vault_registry = VaultRegistry {
        admin,
        mint,
        vault_token_account,
        total_deposits: 5_000_000_000,
        interest_rate_bps: 1000,
        merkle_root,
        bump: 254,
        created_at: 9876543210,
        last_rate_update: 9876543210,
    };

    // Verify all fields
    assert_eq!(vault_registry.admin, admin);
    assert_eq!(vault_registry.mint, mint);
    assert_eq!(vault_registry.vault_token_account, vault_token_account);
    assert_eq!(vault_registry.total_deposits, 5_000_000_000);
    assert_eq!(vault_registry.interest_rate_bps, 1000);
    assert_eq!(vault_registry.merkle_root, merkle_root);
    assert_eq!(vault_registry.bump, 254);
    assert_eq!(vault_registry.created_at, 9876543210);
    assert_eq!(vault_registry.last_rate_update, 9876543210);

    println!("test_vault_registry_structure passed");
}

#[test]
fn test_transfer_hook_error() {
    use crate::errors::TransferHookError;

    // Verify error codes are defined
    let error = TransferHookError::InvalidTransfer;
    let anchor_error: anchor_lang::error::Error = error.into();

    // Error should have a message
    assert!(anchor_error.to_string().contains("transfer"));

    println!("test_transfer_hook_error passed");
}

// ====================================================================
// Note: Full integration tests for transfer hook validation are in:
// programs/interest-bearing-vault/src/tests/mod.rs
//
// Testing the transfer hook requires:
// 1. Full Token-2022 setup with transfer hook extension
// 2. Both programs loaded (vault + transfer-hook)
// 3. Token-2022 transfer instruction (which triggers hook automatically)
//
// See test_initialize_vault, test_deposit_with_valid_proof, and test_withdraw
// in the vault tests for comprehensive integration testing.
// ====================================================================
