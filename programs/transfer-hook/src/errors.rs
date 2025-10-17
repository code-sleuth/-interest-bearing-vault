use anchor_lang::prelude::*;

#[error_code]
pub enum TransferHookError {
    #[msg("Invalid transfer: user-to-user transfers are not allowed")]
    InvalidTransfer,

    #[msg("Invalid vault registry")]
    InvalidVaultRegistry,
}
