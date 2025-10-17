#![cfg(test)]

use std::path::PathBuf;

use anchor_lang::prelude::AccountMeta;
use anchor_lang::{AccountDeserialize, InstructionData};
use litesvm::LiteSVM;
use solana_instruction::Instruction;
use solana_keypair::Keypair;
use solana_native_token::LAMPORTS_PER_SOL;
use solana_pubkey::Pubkey;
use solana_sdk_ids::system_program;
use solana_signer::Signer;
use solana_transaction::Transaction;

use crate::{constants::*, state::VaultRegistry, utils::create_merkle_leaf};

const VAULT_PROGRAM_ID: Pubkey =
    solana_pubkey::pubkey!("4mV62MVDqfbeNtVcjK9RwVqPPkBthGYVDDzFASLsSqjm");
const TRANSFER_HOOK_PROGRAM_ID: Pubkey =
    solana_pubkey::pubkey!("FcXXuQrBabmiqgJN8h3BpfQc4Rscz6fnZKakeEa6kVxB");

/// Setup LiteSVM instance with both programs loaded
fn setup() -> (LiteSVM, Keypair) {
    let mut svm = LiteSVM::new();
    let payer = Keypair::new();

    svm.airdrop(&payer.pubkey(), 100 * LAMPORTS_PER_SOL)
        .expect("Failed to airdrop");

    // Load interest-bearing-vault program
    let vault_so_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/deploy/interest_bearing_vault.so");
    let vault_program_data = std::fs::read(vault_so_path).expect("Failed to read vault SO file");
    svm.add_program(VAULT_PROGRAM_ID, &vault_program_data);

    // Load transfer-hook program
    let hook_so_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/deploy/transfer_hook.so");
    let hook_program_data =
        std::fs::read(hook_so_path).expect("Failed to read transfer-hook SO file");
    svm.add_program(TRANSFER_HOOK_PROGRAM_ID, &hook_program_data);

    (svm, payer)
}

/// Create merkle tree from list of whitelisted users
/// Returns (root, proofs) where proofs[i] is the proof for leaves[i]
fn create_merkle_tree(users_and_amounts: &[(Pubkey, u64)]) -> ([u8; 32], Vec<Vec<[u8; 32]>>) {
    // Create leaves from user pubkeys and max amounts
    let leaves: Vec<[u8; 32]> = users_and_amounts
        .iter()
        .map(|(user, max_amount)| create_merkle_leaf(user, *max_amount))
        .collect();

    if leaves.is_empty() {
        return ([0u8; 32], vec![]);
    }

    if leaves.len() == 1 {
        return (leaves[0], vec![vec![]]);
    }

    // Build tree level by level, tracking all levels for proof generation
    let mut tree_levels: Vec<Vec<[u8; 32]>> = vec![leaves.clone()];
    let mut current_level = leaves.clone();

    while current_level.len() > 1 {
        let mut next_level = Vec::new();

        for chunk in current_level.chunks(2) {
            if chunk.len() == 2 {
                let parent = hash_pair(&chunk[0], &chunk[1]);
                next_level.push(parent);
            } else {
                // Odd one out - promote as-is
                next_level.push(chunk[0]);
            }
        }

        tree_levels.push(next_level.clone());
        current_level = next_level;
    }

    let root = tree_levels.last().unwrap()[0];

    // Generate proofs for each leaf
    let mut all_proofs: Vec<Vec<[u8; 32]>> = vec![];

    for leaf_idx in 0..leaves.len() {
        let mut proof = vec![];
        let mut idx = leaf_idx;

        for level in 0..(tree_levels.len() - 1) {
            // Find sibling
            let sibling_idx = if idx % 2 == 0 { idx + 1 } else { idx - 1 };

            if sibling_idx < tree_levels[level].len() {
                proof.push(tree_levels[level][sibling_idx]);
            }

            idx /= 2;
        }

        all_proofs.push(proof);
    }

    (root, all_proofs)
}

/// Custom hash pair function (matches utils.rs implementation)
fn hash_pair(a: &[u8; 32], b: &[u8; 32]) -> [u8; 32] {
    let mut result = [0u8; 32];
    let (first, second) = if a <= b { (a, b) } else { (b, a) };

    for i in 0..32 {
        result[i] = first[i] ^ second[i] ^ ((i as u8).wrapping_mul(7));
    }

    result
}

#[test]
fn test_initialize_vault() {
    let (mut svm, admin) = setup();

    // Create mint keypair
    let mint = Keypair::new();

    // Derive PDAs
    let (vault_registry, _bump) = Pubkey::find_program_address(&[VAULT_SEED], &VAULT_PROGRAM_ID);

    let vault_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &vault_registry,
            &mint.pubkey(),
            &spl_token_2022::ID,
        );

    let (extra_account_meta_list, _bump) = Pubkey::find_program_address(
        &[EXTRA_ACCOUNT_METAS_SEED, mint.pubkey().as_ref()],
        &VAULT_PROGRAM_ID,
    );

    // Create merkle tree with admin whitelisted for 10 tokens
    let whitelisted_users = vec![(admin.pubkey(), 10_000_000_000)];
    let (merkle_root, _proofs) = create_merkle_tree(&whitelisted_users);

    let initial_interest_rate: i16 = 500; // 5%

    // Build instruction manually
    let ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),               // admin
            AccountMeta::new(vault_registry, false),              // vault_registry
            AccountMeta::new(mint.pubkey(), true),                // mint
            AccountMeta::new(vault_token_account, false),         // vault_token_account
            AccountMeta::new(extra_account_meta_list, false),     // extra_account_meta_list
            AccountMeta::new_readonly(spl_token_2022::ID, false), // token_program
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false), // associated_token_program
            AccountMeta::new_readonly(system_program::ID, false),               // system_program
        ],
        data: crate::instruction::InitializeVault {
            initial_interest_rate,
            merkle_root,
        }
        .data(),
    };

    // Send transaction
    let recent_blockhash = svm.latest_blockhash();
    let tx = Transaction::new_signed_with_payer(
        &[ix],
        Some(&admin.pubkey()),
        &[&admin, &mint],
        recent_blockhash,
    );

    let result = svm.send_transaction(tx);
    assert!(
        result.is_ok(),
        "Initialize vault failed: {:?}",
        result.err()
    );

    // Verify VaultRegistry was created
    let vault_account = svm
        .get_account(&vault_registry)
        .expect("VaultRegistry should exist");

    let vault_data = VaultRegistry::try_deserialize(&mut vault_account.data.as_slice())
        .expect("Failed to deserialize VaultRegistry");

    assert_eq!(vault_data.admin, admin.pubkey());
    assert_eq!(vault_data.mint, mint.pubkey());
    assert_eq!(vault_data.vault_token_account, vault_token_account);
    assert_eq!(vault_data.interest_rate_bps, initial_interest_rate);
    assert_eq!(vault_data.merkle_root, merkle_root);
    assert_eq!(vault_data.total_deposits, 0);

    // Verify mint exists
    let mint_account = svm.get_account(&mint.pubkey()).expect("Mint should exist");
    assert_eq!(mint_account.owner, spl_token_2022::ID);

    println!("test_initialize_vault passed");
}

#[test]
fn test_deposit_with_valid_proof() {
    let (mut svm, admin) = setup();

    // Initialize vault
    let mint = Keypair::new();
    let (vault_registry, _) = Pubkey::find_program_address(&[VAULT_SEED], &VAULT_PROGRAM_ID);
    let vault_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &vault_registry,
            &mint.pubkey(),
            &spl_token_2022::ID,
        );
    let (extra_account_meta_list, _) = Pubkey::find_program_address(
        &[EXTRA_ACCOUNT_METAS_SEED, mint.pubkey().as_ref()],
        &VAULT_PROGRAM_ID,
    );

    let max_amount = 10_000_000_000u64;
    let whitelisted_users = vec![(admin.pubkey(), max_amount)];
    let (merkle_root, proofs) = create_merkle_tree(&whitelisted_users);
    let initial_interest_rate: i16 = 500;

    // Initialize vault
    let init_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), true),
            AccountMeta::new(vault_token_account, false),
            AccountMeta::new(extra_account_meta_list, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::InitializeVault {
            initial_interest_rate,
            merkle_root,
        }
        .data(),
    };

    let init_tx = Transaction::new_signed_with_payer(
        &[init_ix],
        Some(&admin.pubkey()),
        &[&admin, &mint],
        svm.latest_blockhash(),
    );

    svm.send_transaction(init_tx)
        .expect("Initialize vault failed");

    // Deposit
    let user_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &admin.pubkey(),
            &mint.pubkey(),
            &spl_token_2022::ID,
        );

    let deposit_amount = 1_000_000_000u64; // 1 token

    let deposit_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),               // user
            AccountMeta::new(vault_registry, false),              // vault_registry
            AccountMeta::new(mint.pubkey(), false),               // mint
            AccountMeta::new(user_token_account, false),          // user_token_account
            AccountMeta::new_readonly(spl_token_2022::ID, false), // token_program
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false), // associated_token_program
            AccountMeta::new_readonly(system_program::ID, false),               // system_program
        ],
        data: crate::instruction::Deposit {
            amount: deposit_amount,
            merkle_proof: proofs[0].clone(),
            max_amount,
        }
        .data(),
    };

    let deposit_tx = Transaction::new_signed_with_payer(
        &[deposit_ix],
        Some(&admin.pubkey()),
        &[&admin],
        svm.latest_blockhash(),
    );

    let result = svm.send_transaction(deposit_tx);
    assert!(result.is_ok(), "Deposit failed: {:?}", result.err());

    // Verify vault registry updated
    let vault_account = svm
        .get_account(&vault_registry)
        .expect("VaultRegistry should exist");
    let vault_data = VaultRegistry::try_deserialize(&mut vault_account.data.as_slice())
        .expect("Failed to deserialize VaultRegistry");
    assert_eq!(vault_data.total_deposits, deposit_amount);

    println!("test_deposit_with_valid_proof passed");
}

#[test]
fn test_deposit_with_invalid_proof_fails() {
    let (mut svm, admin) = setup();
    let unauthorized_user = Keypair::new();

    svm.airdrop(&unauthorized_user.pubkey(), 10 * LAMPORTS_PER_SOL)
        .expect("Failed to airdrop");

    // Initialize vault with only admin whitelisted
    let mint = Keypair::new();
    let (vault_registry, _) = Pubkey::find_program_address(&[VAULT_SEED], &VAULT_PROGRAM_ID);
    let vault_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &vault_registry,
            &mint.pubkey(),
            &spl_token_2022::ID,
        );
    let (extra_account_meta_list, _) = Pubkey::find_program_address(
        &[EXTRA_ACCOUNT_METAS_SEED, mint.pubkey().as_ref()],
        &VAULT_PROGRAM_ID,
    );

    let whitelisted_users = vec![(admin.pubkey(), 10_000_000_000)];
    let (merkle_root, _proofs) = create_merkle_tree(&whitelisted_users);

    // Initialize
    let init_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), true),
            AccountMeta::new(vault_token_account, false),
            AccountMeta::new(extra_account_meta_list, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::InitializeVault {
            initial_interest_rate: 500,
            merkle_root,
        }
        .data(),
    };

    let tx = Transaction::new_signed_with_payer(
        &[init_ix],
        Some(&admin.pubkey()),
        &[&admin, &mint],
        svm.latest_blockhash(),
    );
    svm.send_transaction(tx).expect("Init failed");

    // Try to deposit as unauthorized user with invalid proof
    let user_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &unauthorized_user.pubkey(),
            &mint.pubkey(),
            &spl_token_2022::ID,
        );

    let deposit_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(unauthorized_user.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), false),
            AccountMeta::new(user_token_account, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::Deposit {
            amount: 1_000_000_000,
            merkle_proof: vec![], // Invalid empty proof
            max_amount: 10_000_000_000,
        }
        .data(),
    };

    let tx = Transaction::new_signed_with_payer(
        &[deposit_ix],
        Some(&unauthorized_user.pubkey()),
        &[&unauthorized_user],
        svm.latest_blockhash(),
    );

    let result = svm.send_transaction(tx);
    assert!(
        result.is_err(),
        "Deposit should fail with invalid merkle proof"
    );

    println!("test_deposit_with_invalid_proof_fails passed");
}

#[test]
fn test_deposit_exceeds_whitelist_limit_fails() {
    let (mut svm, admin) = setup();

    // Initialize vault
    let mint = Keypair::new();
    let (vault_registry, _) = Pubkey::find_program_address(&[VAULT_SEED], &VAULT_PROGRAM_ID);
    let vault_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &vault_registry,
            &mint.pubkey(),
            &spl_token_2022::ID,
        );
    let (extra_account_meta_list, _) = Pubkey::find_program_address(
        &[EXTRA_ACCOUNT_METAS_SEED, mint.pubkey().as_ref()],
        &VAULT_PROGRAM_ID,
    );

    let max_amount = 1_000_000_000u64; // Limit to 1 token
    let whitelisted_users = vec![(admin.pubkey(), max_amount)];
    let (merkle_root, proofs) = create_merkle_tree(&whitelisted_users);

    // Initialize
    let init_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), true),
            AccountMeta::new(vault_token_account, false),
            AccountMeta::new(extra_account_meta_list, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::InitializeVault {
            initial_interest_rate: 500,
            merkle_root,
        }
        .data(),
    };

    let tx = Transaction::new_signed_with_payer(
        &[init_ix],
        Some(&admin.pubkey()),
        &[&admin, &mint],
        svm.latest_blockhash(),
    );
    svm.send_transaction(tx).expect("Init failed");

    // Try to deposit MORE than whitelist limit
    let user_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &admin.pubkey(),
            &mint.pubkey(),
            &spl_token_2022::ID,
        );

    let deposit_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), false),
            AccountMeta::new(user_token_account, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::Deposit {
            amount: 1_000_000_001, // Exceeds limit by 1
            merkle_proof: proofs[0].clone(),
            max_amount,
        }
        .data(),
    };

    let tx = Transaction::new_signed_with_payer(
        &[deposit_ix],
        Some(&admin.pubkey()),
        &[&admin],
        svm.latest_blockhash(),
    );

    let result = svm.send_transaction(tx);
    assert!(
        result.is_err(),
        "Deposit should fail when exceeding whitelist limit"
    );

    println!("test_deposit_exceeds_whitelist_limit_fails passed");
}

#[test]
fn test_withdraw() {
    let (mut svm, admin) = setup();

    // Initialize and deposit first
    let mint = Keypair::new();
    let (vault_registry, _) = Pubkey::find_program_address(&[VAULT_SEED], &VAULT_PROGRAM_ID);
    let vault_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &vault_registry,
            &mint.pubkey(),
            &spl_token_2022::ID,
        );
    let (extra_account_meta_list, _) = Pubkey::find_program_address(
        &[EXTRA_ACCOUNT_METAS_SEED, mint.pubkey().as_ref()],
        &VAULT_PROGRAM_ID,
    );

    let max_amount = 10_000_000_000u64;
    let whitelisted_users = vec![(admin.pubkey(), max_amount)];
    let (merkle_root, proofs) = create_merkle_tree(&whitelisted_users);

    // Initialize
    let init_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), true),
            AccountMeta::new(vault_token_account, false),
            AccountMeta::new(extra_account_meta_list, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::InitializeVault {
            initial_interest_rate: 500,
            merkle_root,
        }
        .data(),
    };

    let init_tx = Transaction::new_signed_with_payer(
        &[init_ix],
        Some(&admin.pubkey()),
        &[&admin, &mint],
        svm.latest_blockhash(),
    );
    svm.send_transaction(init_tx).expect("Init failed");

    // Deposit
    let user_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &admin.pubkey(),
            &mint.pubkey(),
            &spl_token_2022::ID,
        );
    let deposit_amount = 10_000_000_000u64;

    let deposit_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), false),
            AccountMeta::new(user_token_account, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::Deposit {
            amount: deposit_amount,
            merkle_proof: proofs[0].clone(),
            max_amount,
        }
        .data(),
    };

    let deposit_tx = Transaction::new_signed_with_payer(
        &[deposit_ix],
        Some(&admin.pubkey()),
        &[&admin],
        svm.latest_blockhash(),
    );
    svm.send_transaction(deposit_tx).expect("Deposit failed");

    // Withdraw
    let withdraw_amount = 5_000_000_000u64;

    let withdraw_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new_readonly(admin.pubkey(), true), // user (signer, not mut)
            AccountMeta::new(vault_registry, false),         // vault_registry (mut)
            AccountMeta::new(mint.pubkey(), false),          // mint (mut)
            AccountMeta::new(user_token_account, false),     // user_token_account (mut)
            AccountMeta::new_readonly(spl_token_2022::ID, false), // token_program
        ],
        data: crate::instruction::Withdraw {
            amount: withdraw_amount,
        }
        .data(),
    };

    let withdraw_tx = Transaction::new_signed_with_payer(
        &[withdraw_ix],
        Some(&admin.pubkey()),
        &[&admin],
        svm.latest_blockhash(),
    );

    let result = svm.send_transaction(withdraw_tx);
    assert!(result.is_ok(), "Withdraw failed: {:?}", result.err());

    // Verify total deposits decreased
    let vault_account = svm
        .get_account(&vault_registry)
        .expect("VaultRegistry should exist");
    let vault_data = VaultRegistry::try_deserialize(&mut vault_account.data.as_slice())
        .expect("Failed to deserialize VaultRegistry");
    assert_eq!(vault_data.total_deposits, deposit_amount - withdraw_amount);

    println!("test_withdraw passed");
}

#[test]
fn test_update_whitelist_root() {
    let (mut svm, admin) = setup();

    // Initialize vault
    let mint = Keypair::new();
    let (vault_registry, _) = Pubkey::find_program_address(&[VAULT_SEED], &VAULT_PROGRAM_ID);
    let vault_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &vault_registry,
            &mint.pubkey(),
            &spl_token_2022::ID,
        );
    let (extra_account_meta_list, _) = Pubkey::find_program_address(
        &[EXTRA_ACCOUNT_METAS_SEED, mint.pubkey().as_ref()],
        &VAULT_PROGRAM_ID,
    );

    let user1 = admin.pubkey();
    let whitelisted_users_v1 = vec![(user1, 10_000_000_000)];
    let (merkle_root_v1, _) = create_merkle_tree(&whitelisted_users_v1);

    // Initialize
    let init_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), true),
            AccountMeta::new(vault_token_account, false),
            AccountMeta::new(extra_account_meta_list, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::InitializeVault {
            initial_interest_rate: 500,
            merkle_root: merkle_root_v1,
        }
        .data(),
    };

    let init_tx = Transaction::new_signed_with_payer(
        &[init_ix],
        Some(&admin.pubkey()),
        &[&admin, &mint],
        svm.latest_blockhash(),
    );
    svm.send_transaction(init_tx).expect("Init failed");

    // Update whitelist to add user2
    let user2 = Keypair::new().pubkey();
    let whitelisted_users_v2 = vec![(user2, 5_000_000_000)];
    let (merkle_root_v2, _) = create_merkle_tree(&whitelisted_users_v2);

    let update_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new_readonly(admin.pubkey(), true), // admin (signer)
            AccountMeta::new(vault_registry, false),         // vault_registry (mut)
        ],
        data: crate::instruction::UpdateWhitelistRoot {
            new_merkle_root: merkle_root_v2,
        }
        .data(),
    };

    let update_tx = Transaction::new_signed_with_payer(
        &[update_ix],
        Some(&admin.pubkey()),
        &[&admin],
        svm.latest_blockhash(),
    );

    let result = svm.send_transaction(update_tx);
    assert!(
        result.is_ok(),
        "Update whitelist failed: {:?}",
        result.err()
    );

    // Verify merkle root changed
    let vault_account = svm
        .get_account(&vault_registry)
        .expect("VaultRegistry should exist");
    let vault_data = VaultRegistry::try_deserialize(&mut vault_account.data.as_slice())
        .expect("Failed to deserialize VaultRegistry");
    assert_eq!(vault_data.merkle_root, merkle_root_v2);

    println!("test_update_whitelist_root passed");
}

#[test]
fn test_update_interest_rate() {
    let (mut svm, admin) = setup();

    // Initialize vault
    let mint = Keypair::new();
    let (vault_registry, _) = Pubkey::find_program_address(&[VAULT_SEED], &VAULT_PROGRAM_ID);
    let vault_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &vault_registry,
            &mint.pubkey(),
            &spl_token_2022::ID,
        );
    let (extra_account_meta_list, _) = Pubkey::find_program_address(
        &[EXTRA_ACCOUNT_METAS_SEED, mint.pubkey().as_ref()],
        &VAULT_PROGRAM_ID,
    );

    let whitelisted_users = vec![(admin.pubkey(), 10_000_000_000)];
    let (merkle_root, _) = create_merkle_tree(&whitelisted_users);
    let initial_rate = 500i16;

    // Initialize
    let init_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), true),
            AccountMeta::new(vault_token_account, false),
            AccountMeta::new(extra_account_meta_list, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::InitializeVault {
            initial_interest_rate: initial_rate,
            merkle_root,
        }
        .data(),
    };

    let init_tx = Transaction::new_signed_with_payer(
        &[init_ix],
        Some(&admin.pubkey()),
        &[&admin, &mint],
        svm.latest_blockhash(),
    );
    svm.send_transaction(init_tx).expect("Init failed");

    // Update interest rate
    let new_rate = 1000i16; // 10%

    let update_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new_readonly(admin.pubkey(), true), // admin (signer)
            AccountMeta::new(vault_registry, false),         // vault_registry (mut)
            AccountMeta::new(mint.pubkey(), false),          // mint (mut)
            AccountMeta::new_readonly(spl_token_2022::ID, false), // token_program
        ],
        data: crate::instruction::UpdateInterestRate { new_rate }.data(),
    };

    let update_tx = Transaction::new_signed_with_payer(
        &[update_ix],
        Some(&admin.pubkey()),
        &[&admin],
        svm.latest_blockhash(),
    );

    let result = svm.send_transaction(update_tx);
    assert!(
        result.is_ok(),
        "Update interest rate failed: {:?}",
        result.err()
    );

    // Verify rate changed
    let vault_account = svm
        .get_account(&vault_registry)
        .expect("VaultRegistry should exist");
    let vault_data = VaultRegistry::try_deserialize(&mut vault_account.data.as_slice())
        .expect("Failed to deserialize VaultRegistry");
    assert_eq!(vault_data.interest_rate_bps, new_rate);

    println!("test_update_interest_rate passed");
}

// ============================================================================
// Additional Error Case Tests
// ============================================================================

#[test]
fn test_withdraw_insufficient_balance() {
    let (mut svm, admin) = setup();

    // Initialize and deposit first
    let mint = Keypair::new();
    let (vault_registry, _) = Pubkey::find_program_address(&[VAULT_SEED], &VAULT_PROGRAM_ID);
    let vault_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &vault_registry,
            &mint.pubkey(),
            &spl_token_2022::ID,
        );
    let (extra_account_meta_list, _) = Pubkey::find_program_address(
        &[EXTRA_ACCOUNT_METAS_SEED, mint.pubkey().as_ref()],
        &VAULT_PROGRAM_ID,
    );

    let max_amount = 10_000_000_000u64;
    let whitelisted_users = vec![(admin.pubkey(), max_amount)];
    let (merkle_root, proofs) = create_merkle_tree(&whitelisted_users);

    // Initialize
    let init_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), true),
            AccountMeta::new(vault_token_account, false),
            AccountMeta::new(extra_account_meta_list, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::InitializeVault {
            initial_interest_rate: 500,
            merkle_root,
        }
        .data(),
    };

    svm.send_transaction(Transaction::new_signed_with_payer(
        &[init_ix],
        Some(&admin.pubkey()),
        &[&admin, &mint],
        svm.latest_blockhash(),
    ))
    .expect("Init failed");

    // Deposit small amount
    let user_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &admin.pubkey(),
            &mint.pubkey(),
            &spl_token_2022::ID,
        );
    let deposit_amount = 1_000_000_000u64; // 1 token

    let deposit_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), false),
            AccountMeta::new(user_token_account, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::Deposit {
            amount: deposit_amount,
            merkle_proof: proofs[0].clone(),
            max_amount,
        }
        .data(),
    };

    svm.send_transaction(Transaction::new_signed_with_payer(
        &[deposit_ix],
        Some(&admin.pubkey()),
        &[&admin],
        svm.latest_blockhash(),
    ))
    .expect("Deposit failed");

    // Try to withdraw MORE than balance
    let withdraw_amount = 2_000_000_000u64; // 2 tokens (but only have 1)

    let withdraw_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new_readonly(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), false),
            AccountMeta::new(user_token_account, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
        ],
        data: crate::instruction::Withdraw {
            amount: withdraw_amount,
        }
        .data(),
    };

    let withdraw_tx = Transaction::new_signed_with_payer(
        &[withdraw_ix],
        Some(&admin.pubkey()),
        &[&admin],
        svm.latest_blockhash(),
    );

    let result = svm.send_transaction(withdraw_tx);
    assert!(
        result.is_err(),
        "Withdraw should fail with insufficient balance"
    );

    println!("test_withdraw_insufficient_balance passed");
}

#[test]
fn test_deposit_zero_amount_fails() {
    let (mut svm, admin) = setup();

    // Initialize vault
    let mint = Keypair::new();
    let (vault_registry, _) = Pubkey::find_program_address(&[VAULT_SEED], &VAULT_PROGRAM_ID);
    let vault_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &vault_registry,
            &mint.pubkey(),
            &spl_token_2022::ID,
        );
    let (extra_account_meta_list, _) = Pubkey::find_program_address(
        &[EXTRA_ACCOUNT_METAS_SEED, mint.pubkey().as_ref()],
        &VAULT_PROGRAM_ID,
    );

    let max_amount = 10_000_000_000u64;
    let whitelisted_users = vec![(admin.pubkey(), max_amount)];
    let (merkle_root, proofs) = create_merkle_tree(&whitelisted_users);

    // Initialize
    let init_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), true),
            AccountMeta::new(vault_token_account, false),
            AccountMeta::new(extra_account_meta_list, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::InitializeVault {
            initial_interest_rate: 500,
            merkle_root,
        }
        .data(),
    };

    svm.send_transaction(Transaction::new_signed_with_payer(
        &[init_ix],
        Some(&admin.pubkey()),
        &[&admin, &mint],
        svm.latest_blockhash(),
    ))
    .expect("Init failed");

    // Try to deposit 0
    let user_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &admin.pubkey(),
            &mint.pubkey(),
            &spl_token_2022::ID,
        );

    let deposit_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), false),
            AccountMeta::new(user_token_account, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::Deposit {
            amount: 0, // Zero amount
            merkle_proof: proofs[0].clone(),
            max_amount,
        }
        .data(),
    };

    let tx = Transaction::new_signed_with_payer(
        &[deposit_ix],
        Some(&admin.pubkey()),
        &[&admin],
        svm.latest_blockhash(),
    );

    let result = svm.send_transaction(tx);
    assert!(result.is_err(), "Deposit should fail with zero amount");

    println!("test_deposit_zero_amount_fails passed");
}

#[test]
fn test_withdraw_zero_amount_fails() {
    let (mut svm, admin) = setup();

    // Initialize and deposit
    let mint = Keypair::new();
    let (vault_registry, _) = Pubkey::find_program_address(&[VAULT_SEED], &VAULT_PROGRAM_ID);
    let vault_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &vault_registry,
            &mint.pubkey(),
            &spl_token_2022::ID,
        );
    let (extra_account_meta_list, _) = Pubkey::find_program_address(
        &[EXTRA_ACCOUNT_METAS_SEED, mint.pubkey().as_ref()],
        &VAULT_PROGRAM_ID,
    );

    let max_amount = 10_000_000_000u64;
    let whitelisted_users = vec![(admin.pubkey(), max_amount)];
    let (merkle_root, proofs) = create_merkle_tree(&whitelisted_users);

    // Initialize
    let init_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), true),
            AccountMeta::new(vault_token_account, false),
            AccountMeta::new(extra_account_meta_list, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::InitializeVault {
            initial_interest_rate: 500,
            merkle_root,
        }
        .data(),
    };

    svm.send_transaction(Transaction::new_signed_with_payer(
        &[init_ix],
        Some(&admin.pubkey()),
        &[&admin, &mint],
        svm.latest_blockhash(),
    ))
    .expect("Init failed");

    // Deposit
    let user_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &admin.pubkey(),
            &mint.pubkey(),
            &spl_token_2022::ID,
        );

    let deposit_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), false),
            AccountMeta::new(user_token_account, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::Deposit {
            amount: 5_000_000_000,
            merkle_proof: proofs[0].clone(),
            max_amount,
        }
        .data(),
    };

    svm.send_transaction(Transaction::new_signed_with_payer(
        &[deposit_ix],
        Some(&admin.pubkey()),
        &[&admin],
        svm.latest_blockhash(),
    ))
    .expect("Deposit failed");

    // Try to withdraw 0
    let withdraw_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new_readonly(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), false),
            AccountMeta::new(user_token_account, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
        ],
        data: crate::instruction::Withdraw { amount: 0 }.data(), // Zero amount
    };

    let tx = Transaction::new_signed_with_payer(
        &[withdraw_ix],
        Some(&admin.pubkey()),
        &[&admin],
        svm.latest_blockhash(),
    );

    let result = svm.send_transaction(tx);
    assert!(result.is_err(), "Withdraw should fail with zero amount");

    println!("test_withdraw_zero_amount_fails passed");
}

#[test]
fn test_update_interest_rate_unauthorized_fails() {
    let (mut svm, admin) = setup();
    let unauthorized_user = Keypair::new();

    svm.airdrop(&unauthorized_user.pubkey(), 10 * LAMPORTS_PER_SOL)
        .expect("Failed to airdrop");

    // Initialize vault
    let mint = Keypair::new();
    let (vault_registry, _) = Pubkey::find_program_address(&[VAULT_SEED], &VAULT_PROGRAM_ID);
    let vault_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &vault_registry,
            &mint.pubkey(),
            &spl_token_2022::ID,
        );
    let (extra_account_meta_list, _) = Pubkey::find_program_address(
        &[EXTRA_ACCOUNT_METAS_SEED, mint.pubkey().as_ref()],
        &VAULT_PROGRAM_ID,
    );

    let whitelisted_users = vec![(admin.pubkey(), 10_000_000_000)];
    let (merkle_root, _) = create_merkle_tree(&whitelisted_users);

    // Initialize as admin
    let init_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), true),
            AccountMeta::new(vault_token_account, false),
            AccountMeta::new(extra_account_meta_list, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::InitializeVault {
            initial_interest_rate: 500,
            merkle_root,
        }
        .data(),
    };

    svm.send_transaction(Transaction::new_signed_with_payer(
        &[init_ix],
        Some(&admin.pubkey()),
        &[&admin, &mint],
        svm.latest_blockhash(),
    ))
    .expect("Init failed");

    // Try to update interest rate as unauthorized user
    let update_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new_readonly(unauthorized_user.pubkey(), true), // Wrong signer
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
        ],
        data: crate::instruction::UpdateInterestRate { new_rate: 1000 }.data(),
    };

    let tx = Transaction::new_signed_with_payer(
        &[update_ix],
        Some(&unauthorized_user.pubkey()),
        &[&unauthorized_user],
        svm.latest_blockhash(),
    );

    let result = svm.send_transaction(tx);
    assert!(
        result.is_err(),
        "Update interest rate should fail for unauthorized user"
    );

    println!("test_update_interest_rate_unauthorized_fails passed");
}

#[test]
fn test_update_whitelist_unauthorized_fails() {
    let (mut svm, admin) = setup();
    let unauthorized_user = Keypair::new();

    svm.airdrop(&unauthorized_user.pubkey(), 10 * LAMPORTS_PER_SOL)
        .expect("Failed to airdrop");

    // Initialize vault
    let mint = Keypair::new();
    let (vault_registry, _) = Pubkey::find_program_address(&[VAULT_SEED], &VAULT_PROGRAM_ID);
    let vault_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &vault_registry,
            &mint.pubkey(),
            &spl_token_2022::ID,
        );
    let (extra_account_meta_list, _) = Pubkey::find_program_address(
        &[EXTRA_ACCOUNT_METAS_SEED, mint.pubkey().as_ref()],
        &VAULT_PROGRAM_ID,
    );

    let whitelisted_users = vec![(admin.pubkey(), 10_000_000_000)];
    let (merkle_root, _) = create_merkle_tree(&whitelisted_users);

    // Initialize as admin
    let init_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), true),
            AccountMeta::new(vault_token_account, false),
            AccountMeta::new(extra_account_meta_list, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::InitializeVault {
            initial_interest_rate: 500,
            merkle_root,
        }
        .data(),
    };

    svm.send_transaction(Transaction::new_signed_with_payer(
        &[init_ix],
        Some(&admin.pubkey()),
        &[&admin, &mint],
        svm.latest_blockhash(),
    ))
    .expect("Init failed");

    // Try to update whitelist as unauthorized user
    let new_merkle_root = [42u8; 32];
    let update_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new_readonly(unauthorized_user.pubkey(), true), // Wrong signer
            AccountMeta::new(vault_registry, false),
        ],
        data: crate::instruction::UpdateWhitelistRoot { new_merkle_root }.data(),
    };

    let tx = Transaction::new_signed_with_payer(
        &[update_ix],
        Some(&unauthorized_user.pubkey()),
        &[&unauthorized_user],
        svm.latest_blockhash(),
    );

    let result = svm.send_transaction(tx);
    assert!(
        result.is_err(),
        "Update whitelist should fail for unauthorized user"
    );

    println!("test_update_whitelist_unauthorized_fails passed");
}

#[test]
fn test_update_interest_rate_out_of_bounds_fails() {
    let (mut svm, admin) = setup();

    // Initialize vault
    let mint = Keypair::new();
    let (vault_registry, _) = Pubkey::find_program_address(&[VAULT_SEED], &VAULT_PROGRAM_ID);
    let vault_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &vault_registry,
            &mint.pubkey(),
            &spl_token_2022::ID,
        );
    let (extra_account_meta_list, _) = Pubkey::find_program_address(
        &[EXTRA_ACCOUNT_METAS_SEED, mint.pubkey().as_ref()],
        &VAULT_PROGRAM_ID,
    );

    let whitelisted_users = vec![(admin.pubkey(), 10_000_000_000)];
    let (merkle_root, _) = create_merkle_tree(&whitelisted_users);

    // Initialize
    let init_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), true),
            AccountMeta::new(vault_token_account, false),
            AccountMeta::new(extra_account_meta_list, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::InitializeVault {
            initial_interest_rate: 500,
            merkle_root,
        }
        .data(),
    };

    svm.send_transaction(Transaction::new_signed_with_payer(
        &[init_ix],
        Some(&admin.pubkey()),
        &[&admin, &mint],
        svm.latest_blockhash(),
    ))
    .expect("Init failed");

    // Try to set rate too high (> 10000)
    let update_ix_high = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new_readonly(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
        ],
        data: crate::instruction::UpdateInterestRate {
            new_rate: 10001, // Too high
        }
        .data(),
    };

    let tx = Transaction::new_signed_with_payer(
        &[update_ix_high],
        Some(&admin.pubkey()),
        &[&admin],
        svm.latest_blockhash(),
    );

    let result = svm.send_transaction(tx);
    assert!(
        result.is_err(),
        "Update should fail with rate above MAX_INTEREST_RATE_BPS"
    );

    // Try to set rate too low (< -1000)
    let update_ix_low = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new_readonly(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
        ],
        data: crate::instruction::UpdateInterestRate {
            new_rate: -1001, // Too low
        }
        .data(),
    };

    let tx = Transaction::new_signed_with_payer(
        &[update_ix_low],
        Some(&admin.pubkey()),
        &[&admin],
        svm.latest_blockhash(),
    );

    let result = svm.send_transaction(tx);
    assert!(
        result.is_err(),
        "Update should fail with rate below MIN_INTEREST_RATE_BPS"
    );

    println!("test_update_interest_rate_out_of_bounds_fails passed");
}

// #[test]
// fn test_multiple_deposits_up_to_limit() {
//     let (mut svm, admin) = setup();

//     // Initialize vault
//     let mint = Keypair::new();
//     let (vault_registry, _) = Pubkey::find_program_address(&[VAULT_SEED], &VAULT_PROGRAM_ID);
//     let vault_token_account =
//         anchor_spl::associated_token::get_associated_token_address_with_program_id(
//             &vault_registry,
//             &mint.pubkey(),
//             &spl_token_2022::ID,
//         );
//     let (extra_account_meta_list, _) = Pubkey::find_program_address(
//         &[EXTRA_ACCOUNT_METAS_SEED, mint.pubkey().as_ref()],
//         &VAULT_PROGRAM_ID,
//     );

//     let max_amount = 5_000_000_000u64; // 5 tokens max
//     let whitelisted_users = vec![(admin.pubkey(), max_amount)];
//     let (merkle_root, proofs) = create_merkle_tree(&whitelisted_users);

//     // Initialize
//     let init_ix = Instruction {
//         program_id: VAULT_PROGRAM_ID,
//         accounts: vec![
//             AccountMeta::new(admin.pubkey(), true),
//             AccountMeta::new(vault_registry, false),
//             AccountMeta::new(mint.pubkey(), true),
//             AccountMeta::new(vault_token_account, false),
//             AccountMeta::new(extra_account_meta_list, false),
//             AccountMeta::new_readonly(spl_token_2022::ID, false),
//             AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
//             AccountMeta::new_readonly(system_program::ID, false),
//         ],
//         data: crate::instruction::InitializeVault {
//             initial_interest_rate: 500,
//             merkle_root,
//         }
//         .data(),
//     };

//     svm.send_transaction(Transaction::new_signed_with_payer(
//         &[init_ix],
//         Some(&admin.pubkey()),
//         &[&admin, &mint],
//         svm.latest_blockhash(),
//     ))
//     .expect("Init failed");

//     let user_token_account =
//         anchor_spl::associated_token::get_associated_token_address_with_program_id(
//             &admin.pubkey(),
//             &mint.pubkey(),
//             &spl_token_2022::ID,
//         );

//     // Deposit 1: 2 tokens
//     let deposit_ix1 = Instruction {
//         program_id: VAULT_PROGRAM_ID,
//         accounts: vec![
//             AccountMeta::new(admin.pubkey(), true),
//             AccountMeta::new(vault_registry, false),
//             AccountMeta::new(mint.pubkey(), false),
//             AccountMeta::new(user_token_account, false),
//             AccountMeta::new_readonly(spl_token_2022::ID, false),
//             AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
//             AccountMeta::new_readonly(system_program::ID, false),
//         ],
//         data: crate::instruction::Deposit {
//             amount: 2_000_000_000,
//             merkle_proof: proofs[0].clone(),
//             max_amount,
//         }
//         .data(),
//     };

//     svm.send_transaction(Transaction::new_signed_with_payer(
//         &[deposit_ix1],
//         Some(&admin.pubkey()),
//         &[&admin],
//         svm.latest_blockhash(),
//     ))
//     .expect("Deposit 1 failed");

//     // Deposit 2: 2 more tokens (total 4)
//     svm.warp_to_slot(svm.get_sysvar::<anchor_lang::solana_program::clock::Clock>().slot + 10);

//     let deposit_ix2 = Instruction {
//         program_id: VAULT_PROGRAM_ID,
//         accounts: vec![
//             AccountMeta::new(admin.pubkey(), true),
//             AccountMeta::new(vault_registry, false),
//             AccountMeta::new(mint.pubkey(), false),
//             AccountMeta::new(user_token_account, false),
//             AccountMeta::new_readonly(spl_token_2022::ID, false),
//             AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
//             AccountMeta::new_readonly(system_program::ID, false),
//         ],
//         data: crate::instruction::Deposit {
//             amount: 2_000_000_000,
//             merkle_proof: proofs[0].clone(),
//             max_amount,
//         }
//         .data(),
//     };

//     svm.send_transaction(Transaction::new_signed_with_payer(
//         &[deposit_ix2],
//         Some(&admin.pubkey()),
//         &[&admin],
//         svm.latest_blockhash(),
//     ))
//     .expect("Deposit 2 failed");

//     // Deposit 3: 1 more token (total exactly at 5 limit)
//     svm.warp_to_slot(svm.get_sysvar::<anchor_lang::solana_program::clock::Clock>().slot + 10);

//     let deposit_ix3 = Instruction {
//         program_id: VAULT_PROGRAM_ID,
//         accounts: vec![
//             AccountMeta::new(admin.pubkey(), true),
//             AccountMeta::new(vault_registry, false),
//             AccountMeta::new(mint.pubkey(), false),
//             AccountMeta::new(user_token_account, false),
//             AccountMeta::new_readonly(spl_token_2022::ID, false),
//             AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
//             AccountMeta::new_readonly(system_program::ID, false),
//         ],
//         data: crate::instruction::Deposit {
//             amount: 1_000_000_000,
//             merkle_proof: proofs[0].clone(),
//             max_amount,
//         }
//         .data(),
//     };

//     svm.send_transaction(Transaction::new_signed_with_payer(
//         &[deposit_ix3],
//         Some(&admin.pubkey()),
//         &[&admin],
//         svm.latest_blockhash(),
//     ))
//     .expect("Deposit 3 failed");

//     // Verify total deposits
//     let vault_account = svm.get_account(&vault_registry).expect("Vault should exist");
//     let vault_data = VaultRegistry::try_deserialize(&mut vault_account.data.as_slice())
//         .expect("Failed to deserialize");
//     assert_eq!(vault_data.total_deposits, 5_000_000_000);

//     // Try to deposit 1 more (should fail - exceeds limit)
//     let deposit_ix4 = Instruction {
//         program_id: VAULT_PROGRAM_ID,
//         accounts: vec![
//             AccountMeta::new(admin.pubkey(), true),
//             AccountMeta::new(vault_registry, false),
//             AccountMeta::new(mint.pubkey(), false),
//             AccountMeta::new(user_token_account, false),
//             AccountMeta::new_readonly(spl_token_2022::ID, false),
//             AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
//             AccountMeta::new_readonly(system_program::ID, false),
//         ],
//         data: crate::instruction::Deposit {
//             amount: 1,
//             merkle_proof: proofs[0].clone(),
//             max_amount,
//         }
//         .data(),
//     };

//     let result = svm.send_transaction(Transaction::new_signed_with_payer(
//         &[deposit_ix4],
//         Some(&admin.pubkey()),
//         &[&admin],
//         svm.latest_blockhash(),
//     ));

//     assert!(result.is_err(), "Should fail when exceeding max_amount");

//     println!("test_multiple_deposits_up_to_limit passed");
// }

#[test]
fn test_deposit_after_withdraw() {
    let (mut svm, admin) = setup();

    // Initialize vault
    let mint = Keypair::new();
    let (vault_registry, _) = Pubkey::find_program_address(&[VAULT_SEED], &VAULT_PROGRAM_ID);
    let vault_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &vault_registry,
            &mint.pubkey(),
            &spl_token_2022::ID,
        );
    let (extra_account_meta_list, _) = Pubkey::find_program_address(
        &[EXTRA_ACCOUNT_METAS_SEED, mint.pubkey().as_ref()],
        &VAULT_PROGRAM_ID,
    );

    let max_amount = 10_000_000_000u64;
    let whitelisted_users = vec![(admin.pubkey(), max_amount)];
    let (merkle_root, proofs) = create_merkle_tree(&whitelisted_users);

    // Initialize
    let init_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), true),
            AccountMeta::new(vault_token_account, false),
            AccountMeta::new(extra_account_meta_list, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::InitializeVault {
            initial_interest_rate: 500,
            merkle_root,
        }
        .data(),
    };

    svm.send_transaction(Transaction::new_signed_with_payer(
        &[init_ix],
        Some(&admin.pubkey()),
        &[&admin, &mint],
        svm.latest_blockhash(),
    ))
    .expect("Init failed");

    let user_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &admin.pubkey(),
            &mint.pubkey(),
            &spl_token_2022::ID,
        );

    // Deposit 5 tokens
    let deposit_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), false),
            AccountMeta::new(user_token_account, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::Deposit {
            amount: 5_000_000_000,
            merkle_proof: proofs[0].clone(),
            max_amount,
        }
        .data(),
    };

    svm.send_transaction(Transaction::new_signed_with_payer(
        &[deposit_ix],
        Some(&admin.pubkey()),
        &[&admin],
        svm.latest_blockhash(),
    ))
    .expect("Deposit failed");

    // Withdraw 3 tokens
    svm.warp_to_slot(
        svm.get_sysvar::<anchor_lang::solana_program::clock::Clock>()
            .slot
            + 10,
    );

    let withdraw_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new_readonly(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), false),
            AccountMeta::new(user_token_account, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
        ],
        data: crate::instruction::Withdraw {
            amount: 3_000_000_000,
        }
        .data(),
    };

    svm.send_transaction(Transaction::new_signed_with_payer(
        &[withdraw_ix],
        Some(&admin.pubkey()),
        &[&admin],
        svm.latest_blockhash(),
    ))
    .expect("Withdraw failed");

    // Deposit 4 more tokens (should succeed, total would be 6)
    svm.warp_to_slot(
        svm.get_sysvar::<anchor_lang::solana_program::clock::Clock>()
            .slot
            + 10,
    );

    let deposit_ix2 = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), false),
            AccountMeta::new(user_token_account, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::Deposit {
            amount: 4_000_000_000,
            merkle_proof: proofs[0].clone(),
            max_amount,
        }
        .data(),
    };

    let result = svm.send_transaction(Transaction::new_signed_with_payer(
        &[deposit_ix2],
        Some(&admin.pubkey()),
        &[&admin],
        svm.latest_blockhash(),
    ));

    assert!(
        result.is_ok(),
        "Deposit after withdraw should succeed: {:?}",
        result.err()
    );

    // Verify final total
    let vault_account = svm
        .get_account(&vault_registry)
        .expect("Vault should exist");
    let vault_data = VaultRegistry::try_deserialize(&mut vault_account.data.as_slice())
        .expect("Failed to deserialize");
    // Total deposits tracks actual total: 5 - 3 + 4 = 6
    assert_eq!(vault_data.total_deposits, 6_000_000_000);

    println!("test_deposit_after_withdraw passed");
}

#[test]
fn test_full_deposit_then_full_withdraw() {
    let (mut svm, admin) = setup();

    // Initialize vault
    let mint = Keypair::new();
    let (vault_registry, _) = Pubkey::find_program_address(&[VAULT_SEED], &VAULT_PROGRAM_ID);
    let vault_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &vault_registry,
            &mint.pubkey(),
            &spl_token_2022::ID,
        );
    let (extra_account_meta_list, _) = Pubkey::find_program_address(
        &[EXTRA_ACCOUNT_METAS_SEED, mint.pubkey().as_ref()],
        &VAULT_PROGRAM_ID,
    );

    let max_amount = 10_000_000_000u64;
    let whitelisted_users = vec![(admin.pubkey(), max_amount)];
    let (merkle_root, proofs) = create_merkle_tree(&whitelisted_users);

    // Initialize
    let init_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), true),
            AccountMeta::new(vault_token_account, false),
            AccountMeta::new(extra_account_meta_list, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::InitializeVault {
            initial_interest_rate: 500,
            merkle_root,
        }
        .data(),
    };

    svm.send_transaction(Transaction::new_signed_with_payer(
        &[init_ix],
        Some(&admin.pubkey()),
        &[&admin, &mint],
        svm.latest_blockhash(),
    ))
    .expect("Init failed");

    let user_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &admin.pubkey(),
            &mint.pubkey(),
            &spl_token_2022::ID,
        );

    // Deposit full max amount
    let deposit_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), false),
            AccountMeta::new(user_token_account, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::Deposit {
            amount: max_amount,
            merkle_proof: proofs[0].clone(),
            max_amount,
        }
        .data(),
    };

    svm.send_transaction(Transaction::new_signed_with_payer(
        &[deposit_ix],
        Some(&admin.pubkey()),
        &[&admin],
        svm.latest_blockhash(),
    ))
    .expect("Deposit failed");

    // Verify deposit
    let vault_account = svm
        .get_account(&vault_registry)
        .expect("Vault should exist");
    let vault_data = VaultRegistry::try_deserialize(&mut vault_account.data.as_slice())
        .expect("Failed to deserialize");
    assert_eq!(vault_data.total_deposits, max_amount);

    // Withdraw full amount
    let withdraw_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new_readonly(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), false),
            AccountMeta::new(user_token_account, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
        ],
        data: crate::instruction::Withdraw { amount: max_amount }.data(),
    };

    let result = svm.send_transaction(Transaction::new_signed_with_payer(
        &[withdraw_ix],
        Some(&admin.pubkey()),
        &[&admin],
        svm.latest_blockhash(),
    ));

    assert!(result.is_ok(), "Full withdraw should succeed");

    // Verify total deposits is now 0
    let vault_account = svm
        .get_account(&vault_registry)
        .expect("Vault should exist");
    let vault_data = VaultRegistry::try_deserialize(&mut vault_account.data.as_slice())
        .expect("Failed to deserialize");
    assert_eq!(vault_data.total_deposits, 0);

    println!("test_full_deposit_then_full_withdraw passed");
}

// ============================================================================
// Multi-User Tests
// ============================================================================

#[test]
fn test_multiple_users_deposit_withdraw() {
    let (mut svm, admin) = setup();
    let user2 = Keypair::new();
    let user3 = Keypair::new();

    // Airdrop to users
    svm.airdrop(&user2.pubkey(), 10 * LAMPORTS_PER_SOL)
        .expect("Failed to airdrop to user2");
    svm.airdrop(&user3.pubkey(), 10 * LAMPORTS_PER_SOL)
        .expect("Failed to airdrop to user3");

    // Initialize vault
    let mint = Keypair::new();
    let (vault_registry, _) = Pubkey::find_program_address(&[VAULT_SEED], &VAULT_PROGRAM_ID);
    let vault_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &vault_registry,
            &mint.pubkey(),
            &spl_token_2022::ID,
        );
    let (extra_account_meta_list, _) = Pubkey::find_program_address(
        &[EXTRA_ACCOUNT_METAS_SEED, mint.pubkey().as_ref()],
        &VAULT_PROGRAM_ID,
    );

    // Whitelist 3 users with different limits
    let whitelisted_users = vec![
        (admin.pubkey(), 10_000_000_000u64), // 10 tokens
        (user2.pubkey(), 5_000_000_000u64),  // 5 tokens
        (user3.pubkey(), 3_000_000_000u64),  // 3 tokens
    ];
    let (merkle_root, proofs) = create_merkle_tree(&whitelisted_users);

    // Initialize
    let init_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), true),
            AccountMeta::new(vault_token_account, false),
            AccountMeta::new(extra_account_meta_list, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::InitializeVault {
            initial_interest_rate: 500,
            merkle_root,
        }
        .data(),
    };

    svm.send_transaction(Transaction::new_signed_with_payer(
        &[init_ix],
        Some(&admin.pubkey()),
        &[&admin, &mint],
        svm.latest_blockhash(),
    ))
    .expect("Init failed");

    // User 1 (admin) deposits 8 tokens
    let user1_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &admin.pubkey(),
            &mint.pubkey(),
            &spl_token_2022::ID,
        );

    let deposit_user1_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), false),
            AccountMeta::new(user1_token_account, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::Deposit {
            amount: 8_000_000_000,
            merkle_proof: proofs[0].clone(),
            max_amount: whitelisted_users[0].1,
        }
        .data(),
    };

    svm.send_transaction(Transaction::new_signed_with_payer(
        &[deposit_user1_ix],
        Some(&admin.pubkey()),
        &[&admin],
        svm.latest_blockhash(),
    ))
    .expect("User 1 deposit failed");

    // User 2 deposits 5 tokens (max)
    svm.warp_to_slot(
        svm.get_sysvar::<anchor_lang::solana_program::clock::Clock>()
            .slot
            + 1,
    );

    let user2_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &user2.pubkey(),
            &mint.pubkey(),
            &spl_token_2022::ID,
        );

    let deposit_user2_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(user2.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), false),
            AccountMeta::new(user2_token_account, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::Deposit {
            amount: 5_000_000_000,
            merkle_proof: proofs[1].clone(),
            max_amount: whitelisted_users[1].1,
        }
        .data(),
    };

    svm.send_transaction(Transaction::new_signed_with_payer(
        &[deposit_user2_ix],
        Some(&user2.pubkey()),
        &[&user2],
        svm.latest_blockhash(),
    ))
    .expect("User 2 deposit failed");

    // User 3 deposits 2 tokens
    svm.warp_to_slot(
        svm.get_sysvar::<anchor_lang::solana_program::clock::Clock>()
            .slot
            + 1,
    );

    let user3_token_account =
        anchor_spl::associated_token::get_associated_token_address_with_program_id(
            &user3.pubkey(),
            &mint.pubkey(),
            &spl_token_2022::ID,
        );

    let deposit_user3_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(user3.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), false),
            AccountMeta::new(user3_token_account, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
            AccountMeta::new_readonly(anchor_spl::associated_token::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data: crate::instruction::Deposit {
            amount: 2_000_000_000,
            merkle_proof: proofs[2].clone(),
            max_amount: whitelisted_users[2].1,
        }
        .data(),
    };

    svm.send_transaction(Transaction::new_signed_with_payer(
        &[deposit_user3_ix],
        Some(&user3.pubkey()),
        &[&user3],
        svm.latest_blockhash(),
    ))
    .expect("User 3 deposit failed");

    // Verify total deposits (8 + 5 + 2 = 15)
    let vault_account = svm
        .get_account(&vault_registry)
        .expect("Vault should exist");
    let vault_data = VaultRegistry::try_deserialize(&mut vault_account.data.as_slice())
        .expect("Failed to deserialize");
    assert_eq!(vault_data.total_deposits, 15_000_000_000);

    // User 2 withdraws 3 tokens
    let withdraw_user2_ix = Instruction {
        program_id: VAULT_PROGRAM_ID,
        accounts: vec![
            AccountMeta::new_readonly(user2.pubkey(), true),
            AccountMeta::new(vault_registry, false),
            AccountMeta::new(mint.pubkey(), false),
            AccountMeta::new(user2_token_account, false),
            AccountMeta::new_readonly(spl_token_2022::ID, false),
        ],
        data: crate::instruction::Withdraw {
            amount: 3_000_000_000,
        }
        .data(),
    };

    svm.send_transaction(Transaction::new_signed_with_payer(
        &[withdraw_user2_ix],
        Some(&user2.pubkey()),
        &[&user2],
        svm.latest_blockhash(),
    ))
    .expect("User 2 withdraw failed");

    // Verify total deposits (15 - 3 = 12)
    let vault_account = svm
        .get_account(&vault_registry)
        .expect("Vault should exist");
    let vault_data = VaultRegistry::try_deserialize(&mut vault_account.data.as_slice())
        .expect("Failed to deserialize");
    assert_eq!(vault_data.total_deposits, 12_000_000_000);

    println!("test_multiple_users_deposit_withdraw passed");
}
