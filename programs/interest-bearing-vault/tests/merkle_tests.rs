// Merkle Tree Unit Tests
// These tests validate the merkle proof system without requiring on-chain execution

use anchor_lang::prelude::Pubkey;

// Import program types
use interest_bearing_vault::{
    constants::*,
    utils::{create_merkle_leaf, verify_merkle_proof},
};

/// Helper to build merkle tree from whitelist
fn build_merkle_tree(whitelist: &[(Pubkey, u64)]) -> ([u8; 32], Vec<Vec<[u8; 32]>>) {
    let leaves: Vec<[u8; 32]> = whitelist
        .iter()
        .map(|(pubkey, amount)| create_merkle_leaf(pubkey, *amount))
        .collect();

    if leaves.is_empty() {
        return ([0u8; 32], vec![]);
    }

    if leaves.len() == 1 {
        return (leaves[0], vec![vec![]]);
    }

    // Build the merkle tree level by level
    let mut tree: Vec<Vec<[u8; 32]>> = vec![leaves.clone()];
    let mut current_level = leaves.clone();

    // Build tree bottom-up
    while current_level.len() > 1 {
        let mut next_level = vec![];

        for i in (0..current_level.len()).step_by(2) {
            if i + 1 < current_level.len() {
                let combined = hash_pair(&current_level[i], &current_level[i + 1]);
                next_level.push(combined);
            } else {
                // Odd number: promote the last hash
                next_level.push(current_level[i]);
            }
        }

        tree.push(next_level.clone());
        current_level = next_level;
    }

    let root = tree.last().unwrap()[0];

    // Build proofs for each leaf
    let mut proofs = vec![];
    for leaf_idx in 0..leaves.len() {
        let mut proof = vec![];
        let mut idx = leaf_idx;

        for level in 0..tree.len() - 1 {
            let sibling_idx = if idx % 2 == 0 { idx + 1 } else { idx - 1 };

            if sibling_idx < tree[level].len() {
                proof.push(tree[level][sibling_idx]);
            }

            idx /= 2;
        }

        proofs.push(proof);
    }

    (root, proofs)
}

/// Helper hash function matching the on-chain implementation
fn hash_pair(a: &[u8; 32], b: &[u8; 32]) -> [u8; 32] {
    let mut result = [0u8; 32];
    let (first, second) = if a <= b { (a, b) } else { (b, a) };

    for i in 0..32 {
        result[i] = first[i] ^ second[i] ^ ((i as u8).wrapping_mul(7));
    }

    result
}

#[test]
fn test_merkle_proof_generation() {
    let user1 = Pubkey::new_unique();
    let user2 = Pubkey::new_unique();
    let user3 = Pubkey::new_unique();

    let whitelist = vec![
        (user1, 1_000_000_000),
        (user2, 2_000_000_000),
        (user3, 3_000_000_000),
    ];

    let (root, proofs) = build_merkle_tree(&whitelist);

    // Verify each proof
    for (i, (pubkey, amount)) in whitelist.iter().enumerate() {
        let leaf = create_merkle_leaf(pubkey, *amount);
        assert!(
            verify_merkle_proof(leaf, &proofs[i], root).is_ok(),
            "Proof verification failed for user {}",
            i
        );
    }

    println!("Merkle root: {:?}", root);
    println!("All proofs verified successfully!");
}

#[test]
fn test_pda_derivation() {
    // Derive PDAs
    let (vault_registry, _vault_bump) =
        Pubkey::find_program_address(&[VAULT_SEED], &interest_bearing_vault::ID);

    println!("Vault Registry PDA: {}", vault_registry);

    // Verify it's a valid PDA
    assert!(!vault_registry.is_on_curve());
}

#[test]
fn test_whitelist_size_limits() {
    // Test with different whitelist sizes
    let sizes = vec![1, 10, 100, 1000];

    for size in sizes {
        let whitelist: Vec<(Pubkey, u64)> = (0..size)
            .map(|i| (Pubkey::new_unique(), 1_000_000_000 + i as u64))
            .collect();

        let (root, proofs) = build_merkle_tree(&whitelist);

        // Verify first and last entries
        if size > 0 {
            let first_leaf = create_merkle_leaf(&whitelist[0].0, whitelist[0].1);
            assert!(verify_merkle_proof(first_leaf, &proofs[0], root).is_ok());

            let last_idx = size - 1;
            let last_leaf = create_merkle_leaf(&whitelist[last_idx].0, whitelist[last_idx].1);
            assert!(verify_merkle_proof(last_leaf, &proofs[last_idx], root).is_ok());
        }

        println!("Successfully verified merkle tree with {} entries", size);
    }
}

#[test]
fn test_simple_merkle_tree() {
    let user1 = Pubkey::new_unique();
    let user2 = Pubkey::new_unique();

    let whitelist = vec![(user1, 1000), (user2, 2000)];

    let (root, proofs) = build_merkle_tree(&whitelist);

    // Verify user1's proof
    let leaf1 = create_merkle_leaf(&user1, 1000);
    assert!(verify_merkle_proof(leaf1, &proofs[0], root).is_ok());

    // Verify user2's proof
    let leaf2 = create_merkle_leaf(&user2, 2000);
    assert!(verify_merkle_proof(leaf2, &proofs[1], root).is_ok());

    // Try invalid proof (wrong amount)
    let invalid_leaf = create_merkle_leaf(&user1, 9999);
    assert!(verify_merkle_proof(invalid_leaf, &proofs[0], root).is_err());

    println!("Simple merkle tree test passed!");
}

#[test]
fn test_invalid_merkle_proofs() {
    let user1 = Pubkey::new_unique();
    let user2 = Pubkey::new_unique();
    let user3 = Pubkey::new_unique();

    let whitelist = vec![(user1, 1_000_000), (user2, 2_000_000), (user3, 3_000_000)];

    let (root, proofs) = build_merkle_tree(&whitelist);

    // Test with wrong user's proof
    let leaf1 = create_merkle_leaf(&user1, 1_000_000);
    assert!(
        verify_merkle_proof(leaf1, &proofs[1], root).is_err(),
        "Should fail when using wrong proof"
    );

    // Test with tampered amount
    let tampered_leaf = create_merkle_leaf(&user1, 5_000_000);
    assert!(
        verify_merkle_proof(tampered_leaf, &proofs[0], root).is_err(),
        "Should fail when amount is tampered"
    );

    // Test with wrong pubkey
    let wrong_user = Pubkey::new_unique();
    let wrong_leaf = create_merkle_leaf(&wrong_user, 1_000_000);
    assert!(
        verify_merkle_proof(wrong_leaf, &proofs[0], root).is_err(),
        "Should fail when pubkey is wrong"
    );

    // Test with empty proof (should fail for non-single-leaf tree)
    let empty_proof: Vec<[u8; 32]> = vec![];
    assert!(
        verify_merkle_proof(leaf1, &empty_proof, root).is_err(),
        "Should fail with empty proof"
    );

    println!("Invalid merkle proof tests passed!");
}

#[test]
fn test_single_user_merkle_tree() {
    let user = Pubkey::new_unique();
    let amount = 5_000_000_000u64;

    let whitelist = vec![(user, amount)];
    let (root, proofs) = build_merkle_tree(&whitelist);

    // For single user, the leaf is the root
    let leaf = create_merkle_leaf(&user, amount);
    assert_eq!(root, leaf, "Root should equal leaf for single user");

    // Proof should be empty for single user
    assert_eq!(proofs[0].len(), 0, "Proof should be empty for single user");

    // Verification should still work
    assert!(verify_merkle_proof(leaf, &proofs[0], root).is_ok());

    println!("Single user merkle tree test passed!");
}

#[test]
fn test_odd_number_of_users() {
    let user1 = Pubkey::new_unique();
    let user2 = Pubkey::new_unique();
    let user3 = Pubkey::new_unique();
    let user4 = Pubkey::new_unique();
    let user5 = Pubkey::new_unique();

    // Test with 5 users (odd number)
    let whitelist = vec![
        (user1, 1_000_000),
        (user2, 2_000_000),
        (user3, 3_000_000),
        (user4, 4_000_000),
        (user5, 5_000_000),
    ];

    let (root, proofs) = build_merkle_tree(&whitelist);

    // Verify all proofs work
    for (i, (pubkey, amount)) in whitelist.iter().enumerate() {
        let leaf = create_merkle_leaf(pubkey, *amount);
        assert!(
            verify_merkle_proof(leaf, &proofs[i], root).is_ok(),
            "Proof verification failed for user {} in odd-sized tree",
            i
        );
    }

    println!("Odd number of users test passed!");
}

#[test]
fn test_power_of_two_users() {
    // Test with 4, 8, 16 users (powers of 2)
    let sizes = vec![4, 8, 16];

    for size in sizes {
        let whitelist: Vec<(Pubkey, u64)> = (0..size)
            .map(|i| (Pubkey::new_unique(), 1_000_000 * (i as u64 + 1)))
            .collect();

        let (root, proofs) = build_merkle_tree(&whitelist);

        // Verify all proofs
        for (i, (pubkey, amount)) in whitelist.iter().enumerate() {
            let leaf = create_merkle_leaf(pubkey, *amount);
            assert!(
                verify_merkle_proof(leaf, &proofs[i], root).is_ok(),
                "Proof verification failed for user {} with tree size {}",
                i,
                size
            );
        }

        println!("Power of 2 test passed for {} users", size);
    }
}

#[test]
fn test_large_whitelist_performance() {
    // Test with larger whitelist to ensure performance is reasonable
    let size = 5000;
    let whitelist: Vec<(Pubkey, u64)> = (0..size)
        .map(|i| (Pubkey::new_unique(), 1_000_000_000 + i as u64))
        .collect();

    let start = std::time::Instant::now();
    let (root, proofs) = build_merkle_tree(&whitelist);
    let duration = start.elapsed();

    println!("Built merkle tree for {} users in {:?}", size, duration);

    // Verify a few random entries
    let test_indices = vec![0, size / 4, size / 2, 3 * size / 4, size - 1];
    for idx in test_indices {
        let leaf = create_merkle_leaf(&whitelist[idx].0, whitelist[idx].1);
        assert!(
            verify_merkle_proof(leaf, &proofs[idx], root).is_ok(),
            "Proof verification failed for user {} in large tree",
            idx
        );
    }

    println!("Large whitelist performance test passed!");
}

#[test]
fn test_full_vault_workflow_structure() {
    println!("=== Full Vault Workflow Test Structure ===");

    // Setup accounts
    let admin = Pubkey::new_unique();
    let user1 = Pubkey::new_unique();
    let user2 = Pubkey::new_unique();

    // Build whitelist
    let whitelist = vec![(user1, 5_000_000_000), (user2, 10_000_000_000)];
    let (merkle_root, proofs) = build_merkle_tree(&whitelist);

    println!("Step 1: Setup complete");
    println!("   Admin: {}", admin);
    println!("   User1: {} (max: 5 SOL)", user1);
    println!("   User2: {} (max: 10 SOL)", user2);
    println!("   Merkle Root: {:?}", merkle_root);

    println!("\nStep 2: Verify proofs");
    let leaf1 = create_merkle_leaf(&user1, 5_000_000_000);
    let leaf2 = create_merkle_leaf(&user2, 10_000_000_000);

    assert!(verify_merkle_proof(leaf1, &proofs[0], merkle_root).is_ok());
    assert!(verify_merkle_proof(leaf2, &proofs[1], merkle_root).is_ok());
    println!("   ✓ Both user proofs verified successfully");

    println!("\n ✓ Full workflow test structure complete!");
}
