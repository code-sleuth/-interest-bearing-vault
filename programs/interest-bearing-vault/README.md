# Interest-Bearing Vault

A Solana program built with Anchor that implements an interest-bearing token vault using SPL Token-2022 extensions. The vault allows whitelisted users to deposit tokens and earn interest, with built-in transfer restrictions to prevent user-to-user transfers.

## Overview

This project consists of two Anchor programs that work together:

1. **Interest-Bearing Vault** (`interest-bearing-vault`) - Main program that manages deposits, withdrawals, and vault configuration
2. **Transfer Hook** (`transfer-hook`) - Companion program that enforces transfer restrictions

The vault leverages multiple Token-2022 extensions to create a secure, interest-bearing token system with fine-grained control over token transfers.

## Architecture

### Token-2022 Extensions

The vault utilizes three Token-2022 extensions:

1. **Interest Bearing Config** - Automatically accrues interest on token balances
2. **Transfer Hook** - Validates transfers to prevent user-to-user transactions
3. **Permanent Delegate** - Gives the vault permanent delegate authority

### Transfer Hook System

The transfer hook program (`FcXXuQrBabmiqgJN8h3BpfQc4Rscz6fnZKakeEa6kVxB`) is called automatically by Token-2022 on every transfer. It validates that:
- Transfers only occur between the vault and users
- User-to-user transfers are blocked
- The vault can distribute or collect tokens as needed

### Whitelist System

Access control is implemented via a Merkle tree whitelist:
- Each user has a maximum deposit limit
- Merkle proofs are verified on-chain during deposits
- The admin can update the whitelist by updating the Merkle root
- Whitelist proofs are stored off-chain and provided by users during transactions

## Features

- Interest-bearing tokens with configurable rates (-10% to 100%)
- Whitelist-based access control with per-user deposit limits
- Transfer restrictions (no user-to-user transfers)
- Admin controls for interest rate and whitelist management
- Automatic interest accrual on all token balances
- Built with Anchor framework for type safety and security

## Program Instructions

### 1. Initialize Vault

Creates the vault, initializes the Token-2022 mint with extensions, and sets up the transfer hook.

```rust
pub fn initialize_vault(
    ctx: Context<InitializeVault>,
    initial_interest_rate: i16,
    merkle_root: [u8; 32],
) -> Result<()>
```

**Parameters:**
- `initial_interest_rate`: Interest rate in basis points (e.g., 500 = 5%)
- `merkle_root`: Root hash of the whitelist Merkle tree

**Accounts:**
- `admin` (mut, signer): Vault administrator who pays for initialization
- `vault_registry` (init): PDA storing vault configuration
- `mint` (mut, signer): New Token-2022 mint account
- `vault_token_account` (mut): Vault's associated token account
- `extra_account_meta_list` (mut): PDA for transfer hook metadata

**What it does:**
1. Validates the interest rate is within bounds
2. Creates and initializes the Token-2022 mint with extensions
3. Sets up the transfer hook pointing to the transfer-hook program
4. Creates the vault's token account
5. Initializes the ExtraAccountMetaList for transfer hook validation

### 2. Deposit

Mints tokens to a whitelisted user's account.

```rust
pub fn deposit(
    ctx: Context<Deposit>,
    amount: u64,
    merkle_proof: Vec<[u8; 32]>,
    max_amount: u64,
) -> Result<()>
```

**Parameters:**
- `amount`: Amount to deposit (must be > 0)
- `merkle_proof`: Merkle proof demonstrating user is whitelisted
- `max_amount`: Maximum deposit limit for this user (from whitelist)

**Accounts:**
- `user` (mut, signer): User depositing tokens
- `vault_registry` (mut): Vault configuration PDA
- `mint` (mut): Token-2022 mint
- `user_token_account` (mut): User's associated token account

**Validations:**
- User must be on the whitelist (verified via Merkle proof)
- Amount must not exceed user's maximum allowed balance
- Creates user's token account if it doesn't exist

### 3. Withdraw

Burns tokens from a user's account.

```rust
pub fn withdraw(
    ctx: Context<Withdraw>,
    amount: u64,
) -> Result<()>
```

**Parameters:**
- `amount`: Amount to withdraw (must be > 0)

**Accounts:**
- `user` (signer): User withdrawing tokens
- `vault_registry` (mut): Vault configuration PDA
- `mint` (mut): Token-2022 mint
- `user_token_account` (mut): User's associated token account

**Validations:**
- User must have sufficient balance
- Burns tokens and updates total deposits

### 4. Update Interest Rate

Updates the interest rate for the vault (admin only).

```rust
pub fn update_interest_rate(
    ctx: Context<UpdateInterestRate>,
    new_rate: i16,
) -> Result<()>
```

**Parameters:**
- `new_rate`: New interest rate in basis points

**Accounts:**
- `admin` (signer): Must be the vault admin
- `vault_registry` (mut): Vault configuration PDA
- `mint` (mut): Token-2022 mint

**Validations:**
- Only the admin can call this instruction
- Rate must be between `MIN_INTEREST_RATE_BPS` (-1000) and `MAX_INTEREST_RATE_BPS` (10000)

### 5. Update Whitelist Root

Updates the Merkle root for the whitelist (admin only).

```rust
pub fn update_whitelist_root(
    ctx: Context<UpdateWhitelistRoot>,
    new_merkle_root: [u8; 32],
) -> Result<()>
```

**Parameters:**
- `new_merkle_root`: New Merkle root hash

**Accounts:**
- `admin` (signer): Must be the vault admin
- `vault_registry` (mut): Vault configuration PDA

**Purpose:**
- Update the whitelist when adding/removing users
- Change user deposit limits

## State Accounts

### VaultRegistry

The main configuration account stored as a PDA.

```rust
pub struct VaultRegistry {
    pub admin: Pubkey,                    // Admin authority
    pub mint: Pubkey,                     // Token-2022 mint
    pub vault_token_account: Pubkey,      // Vault's token account
    pub total_deposits: u64,              // Total deposited (before interest)
    pub interest_rate_bps: i16,           // Current interest rate
    pub merkle_root: [u8; 32],            // Whitelist merkle root
    pub bump: u8,                         // PDA bump seed
    pub created_at: i64,                  // Creation timestamp
    pub last_rate_update: i64,            // Last rate update timestamp
}
```

**PDA Derivation:**
```rust
seeds = [b"vault"], bump
```

## Constants

```rust
// PDA Seeds
pub const VAULT_SEED: &[u8] = b"vault";
pub const EXTRA_ACCOUNT_METAS_SEED: &[u8] = b"extra-account-metas";

// Interest Rate Limits
pub const MAX_INTEREST_RATE_BPS: i16 = 10000;  // 100%
pub const MIN_INTEREST_RATE_BPS: i16 = -1000;  // -10%

// Merkle Tree Configuration
pub const MAX_PROOF_DEPTH: usize = 32;  // Supports 2^32 whitelist entries
```

## Error Codes

| Code | Error | Description |
|------|-------|-------------|
| 6000 | InvalidInterestRate | Interest rate out of bounds |
| 6001 | InvalidMerkleProof | User not whitelisted |
| 6002 | ExceedsWhitelistLimit | Deposit exceeds user's limit |
| 6003 | InsufficientBalance | Insufficient balance for withdrawal |
| 6004 | Unauthorized | Only admin can perform action |
| 6005 | InvalidTransfer | User-to-user transfers blocked |
| 6006 | ArithmeticOverflow | Arithmetic overflow occurred |
| 6007 | MerkleProofTooDeep | Merkle proof exceeds max depth |
| 6008 | InvalidVaultTokenAccount | Invalid token account |
| 6009 | ZeroAmount | Cannot deposit/withdraw zero |

## Security Features

### Access Control
- **Admin-only operations**: Interest rate updates and whitelist management
- **Whitelist verification**: Merkle proof validation for deposits
- **Per-user limits**: Maximum deposit amounts enforced

### Transfer Restrictions
- **No user-to-user transfers**: Enforced via transfer hook
- **Vault-only transfers**: Only the vault can distribute or collect tokens
- **Permanent delegate**: Vault has permanent authority over mint

### Validation
- **Amount checks**: No zero-amount operations
- **Balance verification**: Withdrawals check sufficient balance
- **Overflow protection**: Arithmetic operations use checked math
- **Token account validation**: ATA derivation verified

## Usage Example

### 1. Initialize the Vault

```typescript
const initialInterestRate = 500; // 5% APY
const merkleRoot = [...]; // 32-byte merkle root

await program.methods
  .initializeVault(initialInterestRate, merkleRoot)
  .accounts({
    admin: adminKeypair.publicKey,
    vaultRegistry,
    mint: mintKeypair.publicKey,
    vaultTokenAccount,
    extraAccountMetaList,
    tokenProgram: TOKEN_2022_PROGRAM_ID,
    associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
    systemProgram: SystemProgram.programId,
  })
  .signers([adminKeypair, mintKeypair])
  .rpc();
```

### 2. Deposit Tokens

```typescript
const amount = 1_000_000_000; // 1 token (9 decimals)
const merkleProof = [...]; // User's merkle proof
const maxAmount = 5_000_000_000; // 5 tokens max

await program.methods
  .deposit(new BN(amount), merkleProof, new BN(maxAmount))
  .accounts({
    user: userKeypair.publicKey,
    vaultRegistry,
    mint,
    userTokenAccount,
    tokenProgram: TOKEN_2022_PROGRAM_ID,
    associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
    systemProgram: SystemProgram.programId,
  })
  .signers([userKeypair])
  .rpc();
```

### 3. Withdraw Tokens

```typescript
const amount = 500_000_000; // 0.5 tokens

await program.methods
  .withdraw(new BN(amount))
  .accounts({
    user: userKeypair.publicKey,
    vaultRegistry,
    mint,
    userTokenAccount,
    tokenProgram: TOKEN_2022_PROGRAM_ID,
  })
  .signers([userKeypair])
  .rpc();
```

## Whitelist Generation

Use the included example to generate Merkle roots and proofs:

```bash
cargo run --example generate_whitelist
```

The example (`examples/generate_whitelist.rs`) demonstrates how to:
1. Build a Merkle tree from a whitelist
2. Generate the root hash for on-chain storage
3. Generate individual proofs for each user
4. Export data for client usage

### Whitelist Format

```rust
let whitelist = vec![
    (user1_pubkey, 1_000_000_000), // User 1: 1 token max
    (user2_pubkey, 2_000_000_000), // User 2: 2 tokens max
    (user3_pubkey, 5_000_000_000), // User 3: 5 tokens max
];
```

### Storing Proofs

Merkle proofs should be stored off-chain and provided by users during deposit:
- Store in a database indexed by user public key
- Serve via API endpoint for client applications
- Include proof and max_amount in the response

## Development

### Prerequisites

- Rust 1.75+
- Solana CLI 2.0+
- Anchor 0.31.1

### Build

```bash
anchor build
```

### Test

```bash
anchor test
```

### Deploy

```bash
# Deploy to devnet
anchor deploy --provider.cluster devnet

# Deploy to mainnet
anchor deploy --provider.cluster mainnet
```

## Program IDs

- **Interest-Bearing Vault**: `4mV62MVDqfbeNtVcjK9RwVqPPkBthGYVDDzFASLsSqjm`
- **Transfer Hook**: `FcXXuQrBabmiqgJN8h3BpfQc4Rscz6fnZKakeEa6kVxB`

## Project Structure

```
programs/interest-bearing-vault/
├── src/
│   ├── lib.rs                  # Program entrypoint
│   ├── state.rs                # VaultRegistry account
│   ├── constants.rs            # Program constants
│   ├── errors.rs               # Custom error types
│   ├── utils.rs                # Merkle tree utilities
│   └── instructions/
│       ├── initialize_vault.rs # Vault initialization
│       ├── deposit.rs          # Deposit handler
│       ├── withdraw.rs         # Withdrawal handler
│       ├── update_interest_rate.rs
│       └── update_whitelist.rs
├── examples/
│   └── generate_whitelist.rs   # Whitelist generator
└── tests/
    └── merkle_tests.rs         # Merkle tree tests

programs/transfer-hook/
├── src/
│   ├── lib.rs                  # Transfer hook entrypoint
│   ├── state.rs                # Shared state definitions
│   ├── errors.rs               # Error types
│   └── instructions/
│       └── execute.rs          # Transfer validation logic
```
