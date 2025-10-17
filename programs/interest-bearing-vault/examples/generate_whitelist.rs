use anchor_lang::prelude::Pubkey;
use interest_bearing_vault::utils::create_merkle_leaf;

/// Helper function to build merkle tree from whitelist
/// This matches the implementation in tests/vault_tests.rs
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

fn main() {
    println!("=== Merkle Tree Whitelist Generator ===\n");

    // Example whitelist
    // Replace these with your actual user public keys and max amounts
    let whitelist = vec![
        (
            Pubkey::new_unique(), // Replace with actual user pubkey
            1_000_000_000, // 1 SOL
        ),
        (
            Pubkey::new_unique(), // Replace with actual user pubkey
            2_000_000_000, // 2 SOL
        ),
        (
            Pubkey::new_unique(), // Replace with actual user pubkey
            5_000_000_000, // 5 SOL
        ),
    ];

    println!("Building merkle tree for {} users...\n", whitelist.len());

    let (root, proofs) = build_merkle_tree(&whitelist);

    // Print merkle root
    println!("Merkle Root:");
    println!("{:?}\n", root);
    println!("Merkle Root (hex):");
    print_hex(&root);
    println!("\n");

    // Print each user's proof
    for (i, (pubkey, amount)) in whitelist.iter().enumerate() {
        println!("User #{}", i + 1);
        println!("  Pubkey: {}", pubkey);
        println!("  Max Amount: {} lamports ({} SOL)", amount, *amount as f64 / 1_000_000_000.0);
        println!("  Proof Length: {} hashes", proofs[i].len());
        println!("  Proof:");
        for (j, proof_element) in proofs[i].iter().enumerate() {
            print!("    [{}]: ", j);
            print_hex(proof_element);
            println!();
        }
        println!();
    }

    println!("=== Usage Instructions ===");
    println!("1. Use the Merkle Root when calling update_whitelist_root");
    println!("2. Each user needs their specific proof when calling deposit/withdraw");
    println!("3. Store proofs off-chain (e.g., in a JSON file or database)");
    println!("4. Users query your backend to get their proof");
    println!("\nExample: Calling deposit instruction");
    println!("  - amount: <deposit_amount>");
    println!("  - merkle_proof: <user's proof array>");
    println!("  - max_amount: <user's max amount from whitelist>");
}

fn print_hex(bytes: &[u8; 32]) {
    print!("[");
    for (i, byte) in bytes.iter().enumerate() {
        if i > 0 {
            print!(", ");
        }
        print!("{}", byte);
    }
    print!("]");
}
