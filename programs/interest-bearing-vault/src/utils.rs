use anchor_lang::prelude::*;

use crate::constants::MAX_PROOF_DEPTH;
use crate::errors::VaultError;

/// Verify a merkle proof for a given leaf and root
///
/// # Arguments
/// * `leaf` - The leaf hash to verify
/// * `proof` - Array of sibling hashes in the merkle tree
/// * `root` - The expected merkle root
///
/// # Returns
/// * `Result<()>` - Ok if proof is valid, Error otherwise
pub fn verify_merkle_proof(
    leaf: [u8; 32],
    proof: &[[u8; 32]],
    root: [u8; 32],
) -> Result<()> {
    require!(
        proof.len() <= MAX_PROOF_DEPTH,
        VaultError::MerkleProofTooDeep
    );

    let mut computed_hash = leaf;

    for proof_element in proof.iter() {
        computed_hash = hash_pair(&computed_hash, proof_element);
    }

    require!(computed_hash == root, VaultError::InvalidMerkleProof);

    Ok(())
}

/// Hash two nodes together, sorting them first for consistent ordering
///
/// # Arguments
/// * `a` - First hash
/// * `b` - Second hash
///
/// # Returns
/// * `[u8; 32]` - The combined hash
fn hash_pair(a: &[u8; 32], b: &[u8; 32]) -> [u8; 32] {
    let mut result = [0u8; 32];

    // Simple hash combining for merkle tree
    // Sort the hashes to ensure consistent ordering
    let (first, second) = if a <= b { (a, b) } else { (b, a) };

    // XOR the bytes together for simplicity
    // Note: For production, use keccak256 or sha256 with proper external crate
    for i in 0..32 {
        result[i] = first[i] ^ second[i] ^ ((i as u8).wrapping_mul(7));
    }

    result
}

/// Create a merkle tree leaf from a user pubkey and max amount
///
/// # Arguments
/// * `user` - The user's public key
/// * `max_amount` - The maximum amount the user can deposit
///
/// # Returns
/// * `[u8; 32]` - The leaf hash
pub fn create_merkle_leaf(user: &Pubkey, max_amount: u64) -> [u8; 32] {
    let mut leaf = [0u8; 32];
    let user_bytes = user.to_bytes();
    let amount_bytes = max_amount.to_le_bytes();

    // Simple hash for merkle leaf
    // Note: For production, use keccak256 or sha256 with proper external crate
    for i in 0..32 {
        leaf[i] = user_bytes[i] ^ (if i < 8 { amount_bytes[i] } else { 0 });
    }

    leaf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hash_pair_ordering() {
        let hash_a = [1u8; 32];
        let hash_b = [2u8; 32];

        let result1 = hash_pair(&hash_a, &hash_b);
        let result2 = hash_pair(&hash_b, &hash_a);

        assert_eq!(result1, result2, "Hash pair should be order-independent");
    }

    #[test]
    fn test_create_merkle_leaf() {
        let user = Pubkey::new_unique();
        let max_amount = 1_000_000_000u64;

        let leaf = create_merkle_leaf(&user, max_amount);

        assert_eq!(leaf.len(), 32);
    }

    #[test]
    fn test_verify_merkle_proof_simple() {
        // Create two leaves
        let user1 = Pubkey::new_unique();
        let user2 = Pubkey::new_unique();

        let leaf1 = create_merkle_leaf(&user1, 1000);
        let leaf2 = create_merkle_leaf(&user2, 2000);

        // Calculate root
        let root = hash_pair(&leaf1, &leaf2);

        // Verify leaf1 with leaf2 as proof
        let proof = vec![leaf2];
        assert!(verify_merkle_proof(leaf1, &proof, root).is_ok());

        // Verify leaf2 with leaf1 as proof
        let proof = vec![leaf1];
        assert!(verify_merkle_proof(leaf2, &proof, root).is_ok());
    }
}
