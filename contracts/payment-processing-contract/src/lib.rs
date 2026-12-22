// SPDX-License-Identifier: MIT

#![no_std]

extern crate alloc;

#[cfg(feature = "scaffold")]
mod archival;
#[cfg(feature = "scaffold")]
mod audit;
#[cfg(feature = "scaffold")]
mod webhook;
mod error;
mod helper;
#[cfg(feature = "scaffold")]
mod request_validation;
mod response_formatting;
mod storage;
mod types;

#[cfg(test)]
mod repro_tests;
#[cfg(test)]
mod prop_tests;
#[cfg(test)]
mod payer_payment_history_tests;
#[cfg(test)]
mod feature_flag_tests;

use alloc::vec::Vec as RustVec;
use soroban_sdk::{
    contract, contractimpl, token, xdr::ToXdr, Address, Bytes, BytesN, Env, String, Vec,
};

use error::PaymentError;
use types::{
    DataKey, GlobalStats, Merchant, MerchantCategory, MerchantStats, MultisigPayment,
    PaymentFilter, PaymentOrder, PaymentPage, PaymentReceipt, PaymentRecord, PaymentStatus,
    RefundPage, RefundRecord, RefundStatus, SortField, SortOrder,
};

/// Maximum number of subscriptions a single merchant may accumulate (SC-042).
///
/// Bounds the size of `DataKey::MerchantSubscriptions` so that
/// `list_subscriptions_by_merchant` cannot scan an unbounded list and exceed
/// Soroban CPU/memory limits.
pub const MAX_SUBSCRIPTIONS_PER_MERCHANT: u32 = 10_000;

#[contract]
pub struct PaymentContract;

#[contractimpl]
impl PaymentContract {
    // ── Admin ─────────────────────────────────────────────────────────────────
    //
    // Dual-storage pattern (SEC-014)
    // ------------------------------
    // Admin authority is currently persisted under TWO storage keys:
    //
    //   1. `DataKey::Admin` — the legacy single-admin pointer, read by
    //      `helper::require_admin` and other single-admin code paths.
    //   2. `DataKey::AdminConfig` — the multi-sig `AdminConfig` struct holding
    //      the full admin list and signing threshold.
    //
    // INVARIANT: `AdminConfig.admins[0]` must always equal the address stored
    // under `DataKey::Admin`. Every function that mutates admin state
    // (`set_admin`, `transfer_admin`, `update_admin_config`) must preserve
    // this invariant; `set_admin` and `transfer_admin` additionally assert it
    // explicitly before returning. If the two keys ever diverge (e.g. through
    // a partial upgrade), functions that check only `DataKey::Admin` would
    // behave differently from those checking `AdminConfig`, creating an
    // inconsistent permission boundary.
    //
    // TODO(future breaking release): consolidate admin authority into a single
    // storage key (`AdminConfig`) and drop the legacy `DataKey::Admin` pointer.
    // This is a breaking storage-layout change and is therefore deferred.

    /// Assert the SEC-014 dual-storage invariant: the legacy single-admin
    /// pointer (`DataKey::Admin`) must equal `AdminConfig.admins[0]`.
    ///
    /// Returns [`PaymentError::InvalidInput`] if the invariant is violated.
    fn assert_admin_invariant(env: &Env) -> Result<(), PaymentError> {
        let single = storage::get_admin(env).ok_or(PaymentError::InvalidInput)?;
        let config = storage::get_admin_config(env).ok_or(PaymentError::InvalidInput)?;
        let first = config.admins.get(0).ok_or(PaymentError::InvalidInput)?;
        if single != first {
            return Err(PaymentError::InvalidInput);
        }
        Ok(())
    }

    /// One-time admin initialisation. Stores the first admin address.
    pub fn set_admin(env: Env, admins: Vec<Address>, threshold: u32) -> Result<(), PaymentError> {
        storage::bump_instance_ttl(&env);
        if storage::is_paused(&env) { return Err(PaymentError::ContractPaused); }
        if storage::get_admin_config(&env).is_some() || storage::get_admin(&env).is_some() {
            return Err(PaymentError::AdminAlreadySet);
        }
        if admins.is_empty() {
            return Err(PaymentError::InvalidInput);
        }
        let first = admins.get(0).unwrap();
        helper::validate_admin_address(&env, &first)?;
        first.require_auth();
        storage::set_admin(&env, &first);
        storage::set_admin_config(&env, &types::AdminConfig { admins, threshold });
        // SEC-014: enforce the dual-storage invariant before returning.
        Self::assert_admin_invariant(&env)?;
        storage::set_contract_version(&env, 1);
        env.events()
            .publish((DataKey::Admin,), (String::from_str(&env, "admin_set"), first));
        Ok(())
    }

    /// Transfer admin authority to a new address (two-step handoff).
    ///
    /// Both the current admin and the new admin must authorise this call,
    /// ensuring the new admin key is live and in possession of the caller.
    ///
    /// # Parameters
    /// - `current_admin` — The existing admin address; must be authenticated
    ///   and must match the stored admin.
    /// - `new_admin` — The incoming admin address; must also authenticate,
    ///   proving key possession before the transfer is committed.
    ///
    /// # Events
    /// Emits `admin_transferred` with payload `(current_admin, new_admin)`.
    ///
    /// # Errors
    /// - [`PaymentError::Unauthorized`] if `current_admin` is not the stored admin.
    /// - [`PaymentError::InvalidInput`] if `new_admin` is the zero/burn address.
    pub fn transfer_admin(
        env: Env,
        current_admin: Address,
        new_admin: Address,
    ) -> Result<(), PaymentError> {
        storage::bump_instance_ttl(&env);
        if storage::is_paused(&env) { return Err(PaymentError::ContractPaused); }
        // Require auth from both parties — proves the new key is live.
        current_admin.require_auth();
        new_admin.require_auth();
        helper::validate_admin_address(&env, &new_admin)?;
        // Verify current_admin is actually the stored admin.
        let stored = storage::get_admin(&env).ok_or(PaymentError::Unauthorized)?;
        if stored != current_admin {
            return Err(PaymentError::Unauthorized);
        }
        // Update single-admin storage.
        storage::set_admin(&env, &new_admin);
        // If a multi-admin config exists, replace the old admin entry with the new one.
        if let Some(mut config) = storage::get_admin_config(&env) {
            let mut new_admins = Vec::new(&env);
            for addr in config.admins.iter() {
                if addr == current_admin {
                    new_admins.push_back(new_admin.clone());
                } else {
                    new_admins.push_back(addr);
                }
            }
            config.admins = new_admins;
            storage::set_admin_config(&env, &config);
        }
        // SEC-014: enforce the dual-storage invariant before returning.
        Self::assert_admin_invariant(&env)?;
        env.events().publish(
            (String::from_str(&env, "admin_transferred"),),
            (current_admin, new_admin),
        );
        Ok(())
    }

    /// Upgrade the contract WASM and bump the stored contract version.
    ///
    /// Replaces the previous `upgrade` entry point, which updated the WASM but
    /// left `contract_version` untouched, so off-chain tooling could not detect
    /// that a migration had occurred (SC-054).
    ///
    /// The version is incremented by exactly one on every successful upgrade and
    /// a `contract_upgraded` event is emitted with `(old_version, new_version)`.
    ///
    /// # Parameters
    /// - `admin` — The stored admin address; must be authenticated.
    /// - `new_wasm_hash` — The 32-byte hash of the new contract WASM.
    ///
    /// # Events
    /// Emits `contract_upgraded` with payload `(old_version, new_version)`.
    ///
    /// # Errors
    /// - [`PaymentError::Unauthorized`] if `admin` is not the stored admin.
    /// - [`PaymentError::ArithmeticError`] if the version would overflow `u32`.
    pub fn upgrade_contract(
        env: Env,
        admin: Address,
        new_wasm_hash: BytesN<32>,
    ) -> Result<(), PaymentError> {
        storage::bump_instance_ttl(&env);
        if storage::is_paused(&env) { return Err(PaymentError::ContractPaused); }
        helper::require_admin(&env, &admin)?;
        let old_version = storage::get_contract_version(&env);
        let new_version = old_version
            .checked_add(1)
            .ok_or(PaymentError::ArithmeticError)?;
        env.deployer().update_current_contract_wasm(new_wasm_hash);
        storage::set_contract_version(&env, new_version);
        env.events().publish(
            (String::from_str(&env, "contract_upgraded"),),
            (old_version, new_version),
        );
        Ok(())
    }

    /// Set the stored contract version explicitly. Admin only.
    ///
    /// Intended for manual upgrades performed outside `upgrade_contract`
    /// (e.g. when the WASM was already replaced). The version must be strictly
    /// greater than the current one so that off-chain tooling never observes a
    /// version regression.
    ///
    /// # Parameters
    /// - `admin` — The stored admin address; must be authenticated.
    /// - `new_version` — The version to store; must be greater than the current version.
    ///
    /// # Events
    /// Emits `contract_upgraded` with payload `(old_version, new_version)`.
    ///
    /// # Errors
    /// - [`PaymentError::Unauthorized`] if `admin` is not the stored admin.
    /// - [`PaymentError::InvalidInput`] if `new_version` is not greater than the
    ///   current version.
    pub fn set_contract_version(
        env: Env,
        admin: Address,
        new_version: u32,
    ) -> Result<(), PaymentError> {
        storage::bump_instance_ttl(&env);
        helper::require_admin(&env, &admin)?;
        let old_version = storage::get_contract_version(&env);
        if new_version <= old_version {
            return Err(PaymentError::InvalidInput);
        }
        storage::set_contract_version(&env, new_version);
        env.events().publish(
            (String::from_str(&env, "contract_upgraded"),),
            (old_version, new_version),
        );
        Ok(())
    }

    /// Update the admin set and signing threshold.
    ///
    /// Requires the existing threshold of currently-registered admins to
    /// authorise the change (i.e., the change itself must pass multi-sig).
    /// This prevents a single compromised key from unilaterally replacing
    /// the full admin set.
    ///
    /// # Parameters
    /// - `current_admins` — Addresses of the admins authorising this change.
    ///   Must satisfy the current threshold.
    /// - `new_admins` — The new admin address list.
    /// - `new_threshold` — The new signing threshold (1 ≤ threshold ≤ len(new_admins)).
    ///
    /// # Errors
    /// - [`PaymentError::Unauthorized`] if `current_admins` does not satisfy
    ///   the current threshold.
    /// - [`PaymentError::InvalidInput`] if `new_admins` is empty, or
    ///   `new_threshold` is zero or greater than the number of new admins.
    pub fn update_admin_config(
        env: Env,
        current_admins: Vec<Address>,
        new_admins: Vec<Address>,
        new_threshold: u32,
    ) -> Result<(), PaymentError> {
        storage::bump_instance_ttl(&env);
        if storage::is_paused(&env) { return Err(PaymentError::ContractPaused); }
        // The change must be authorised by the existing multi-sig.
        helper::require_multi_admin(&env, current_admins)?;
        if new_admins.is_empty() {
            return Err(PaymentError::InvalidInput);
        }
        if new_threshold == 0 || new_threshold as usize > new_admins.len() as usize {
            return Err(PaymentError::InvalidInput);
        }
        let first = new_admins.get(0).unwrap();
        // Keep single-admin pointer in sync with the first new admin.
        storage::set_admin(&env, &first);
        storage::set_admin_config(&env, &types::AdminConfig {
            admins: new_admins.clone(),
            threshold: new_threshold,
        });
        // SEC-014: keep the dual-storage invariant intact.
        Self::assert_admin_invariant(&env)?;
        env.events().publish(
            (String::from_str(&env, "admin_config_updated"),),
            (new_admins, new_threshold),
        );
        Ok(())
    }

    /// Return the current admin configuration (admin list and threshold).
    pub fn get_admin_config(env: Env) -> Result<types::AdminConfig, PaymentError> {
        storage::bump_instance_ttl(&env);
        storage::get_admin_config(&env).ok_or(PaymentError::Unauthorized)
    }

    pub fn get_version(env: Env) -> u32 {
        storage::bump_instance_ttl(&env);
        storage::get_contract_version(&env)
    }

    /// Set the refund window and grace buffer used by `initiate_refund`. Admin only.
    ///
    /// Replaces the previously hardcoded `REFUND_WINDOW` / `REFUND_GRACE_BUFFER`
    /// compile-time constants (SC-055). Values are stored in instance storage and
    /// default to the original constants until this function is first called.
    ///
    /// # Parameters
    /// - `admin` — Admin address; must be authenticated and satisfy the admin check.
    /// - `window_secs` — Refund window in seconds. Must be within
    ///   [`storage::MIN_REFUND_WINDOW`]..=[`storage::MAX_REFUND_WINDOW`].
    /// - `grace_buffer_secs` — Grace buffer in seconds. Must be within
    ///   [`storage::MIN_REFUND_GRACE_BUFFER`]..=[`storage::MAX_REFUND_GRACE_BUFFER`].
    ///
    /// # Errors
    /// - [`PaymentError::Unauthorized`] if `admin` is not an admin.
    /// - [`PaymentError::InvalidInput`] if either value is out of bounds.
    pub fn set_refund_window(
        env: Env,
        admin: Address,
        window_secs: u64,
        grace_buffer_secs: u64,
    ) -> Result<(), PaymentError> {
        storage::bump_instance_ttl(&env);
        helper::require_admin(&env, &admin)?;
        if window_secs < storage::MIN_REFUND_WINDOW || window_secs > storage::MAX_REFUND_WINDOW {
            return Err(PaymentError::InvalidInput);
        }
        if grace_buffer_secs < storage::MIN_REFUND_GRACE_BUFFER
            || grace_buffer_secs > storage::MAX_REFUND_GRACE_BUFFER
        {
            return Err(PaymentError::InvalidInput);
        }
        storage::set_refund_window(&env, window_secs);
        storage::set_refund_grace_buffer(&env, grace_buffer_secs);
        env.events().publish(
            (String::from_str(&env, "refund_window_set"),),
            (window_secs, grace_buffer_secs),
        );
        Ok(())
    }

    /// Return the currently configured refund window and grace buffer, in seconds.
    pub fn get_refund_window(env: Env) -> (u64, u64) {
        storage::bump_instance_ttl(&env);
        (
            storage::get_refund_window(&env),
            storage::get_refund_grace_buffer(&env),
        )
    }

    /// Health check endpoint for monitoring systems (BE-007).
    ///
    /// Returns the current ledger timestamp (`env.ledger().timestamp()`), which
    /// is the `close_time` of the most-recently closed ledger as reported by the
    /// validator quorum.  Because this function makes **no state-mutating calls**
    /// it is safe to invoke as frequently as needed without triggering surge
    /// pricing or consuming write-fee budget.
    ///
    /// ## Recommended usage
    ///
    /// Off-chain monitoring systems should call `ping` every **5 minutes** via
    /// Stellar RPC (simulation mode, no account sequence consumed):
    ///
    /// ```bash
    /// stellar contract invoke --id $CONTRACT_ID --source-account <KEY> \
    ///   --network testnet -- ping
    /// ```
    ///
    /// A successful response (any `u64` value) confirms the contract is live and
    /// accessible.  An error or timeout indicates a liveness problem.
    ///
    /// ## Return value
    ///
    /// The ledger `close_time` in Unix seconds (UTC).  Compare this value
    /// against wall-clock time to detect severely stale ledger heads.
    pub fn ping(env: Env) -> u64 {
        env.ledger().timestamp()
    }

    /// Extend the instance storage TTL so the contract never goes dormant.
    ///
    /// Instance storage holds Admin, GlobalStats, CleanupPeriod, and
    /// DefaultMultisigExpiry. If the contract goes dormant and instance storage
    /// expires the contract becomes unusable. This function is callable by
    /// anyone and should be invoked periodically to keep the contract alive.
    pub fn bump_instance_ttl(env: Env) {
        storage::bump_instance_ttl(&env);
    }

    // ── Emergency stop (SEC-010) ──────────────────────────────────────────────

    /// Pause the contract, blocking all state-mutating operations.
    ///
    /// Use this as an emergency stop when a critical vulnerability is discovered
    /// post-deployment. Read-only query functions remain accessible while paused.
    /// Only the admin may call this function.
    ///
    /// # Errors
    /// - [`PaymentError::Unauthorized`] if `admin` is not the stored admin.
    pub fn pause(env: Env, admin: Address) -> Result<(), PaymentError> {
        storage::bump_instance_ttl(&env);
        helper::require_admin(&env, &admin)?;
        storage::set_paused(&env, true);
        env.events().publish(
            (String::from_str(&env, "contract_paused"),),
            admin,
        );
        Ok(())
    }

    /// Resume the contract after it has been paused.
    ///
    /// Re-enables all state-mutating operations. Only the admin may call this.
    ///
    /// # Errors
    /// - [`PaymentError::Unauthorized`] if `admin` is not the stored admin.
    pub fn unpause(env: Env, admin: Address) -> Result<(), PaymentError> {
        storage::bump_instance_ttl(&env);
        helper::require_admin(&env, &admin)?;
        storage::set_paused(&env, false);
        env.events().publish(
            (String::from_str(&env, "contract_unpaused"),),
            admin,
        );
        Ok(())
    }

    /// Returns `true` if the contract is currently paused.
    pub fn is_paused(env: Env) -> bool {
        storage::bump_instance_ttl(&env);
        storage::is_paused(&env)
    }

    // ── Merchant management ───────────────────────────────────────────────────

    /// Register a new merchant on the contract.
    ///
    /// # Parameters
    /// - `merchant_address` — The address that will own this merchant profile.
    /// - `name` — Display name (max 64 bytes).
    /// - `description` — Short description (max 256 bytes).
    /// - `contact_info` — Printable ASCII contact string (max 128 bytes).
    /// - `category` — Merchant category enum.
    /// - `signing_public_key` — Optional ed25519 public key used to verify
    ///   payment signatures. Pass `None` to skip signature verification.
    ///
    /// # Errors
    /// - [`PaymentError::MerchantAlreadyRegistered`] if the address is already registered.
    /// - [`PaymentError::Unauthorized`] if whitelist mode is on and the address is not approved.
    /// - [`PaymentError::InvalidInput`] if any string field exceeds its length limit.
    pub fn register_merchant(
        env: Env,
        merchant_address: Address,
        name: String,
        description: String,
        contact_info: String,
        category: MerchantCategory,
        signing_public_key: Option<BytesN<32>>,
    ) -> Result<(), PaymentError> {
        storage::bump_instance_ttl(&env);
        if storage::is_paused(&env) { return Err(PaymentError::ContractPaused); }
        merchant_address.require_auth();
        if storage::get_merchant(&env, &merchant_address).is_some() {
            return Err(PaymentError::MerchantAlreadyRegistered);
        }
        if storage::is_whitelist_enabled(&env)
            && !storage::is_whitelisted(&env, &merchant_address)
        {
            return Err(PaymentError::Unauthorized);
        }
        helper::validate_merchant_fields(&name, &description, &contact_info)?;
        let merchant = Merchant {
            address: merchant_address.clone(),
            name,
            description,
            contact_info,
            category,
            active: true,
            registered_at: env.ledger().timestamp(),
            signing_public_key,
            tier: MerchantTier::Unverified,
        };
        storage::save_merchant(&env, &merchant);
        env.events().publish(
            (String::from_str(&env, "merchant_registered"),),
            merchant_address,
        );
        Ok(())
    }

    /// Assign a KYC / verification tier to a merchant (MISC-012).
    ///
    /// All merchants start at [`MerchantTier::Unverified`] at registration.
    /// Only an admin (via the multi-sig threshold) may upgrade or downgrade
    /// a merchant's tier, after completing the corresponding off-chain KYC
    /// process. See `docs/MERCHANT_TIERS.md` for tier criteria and the
    /// upgrade process.
    ///
    /// # Parameters
    /// - `admins` — Admin addresses satisfying the multi-sig threshold.
    /// - `merchant_address` — The merchant whose tier is being changed.
    /// - `tier` — The new tier to assign.
    ///
    /// # Errors
    /// - [`PaymentError::Unauthorized`] if the admin multi-sig check fails.
    /// - [`PaymentError::MerchantNotFound`] if the merchant does not exist.
    ///
    /// # Events
    /// Emits `merchant_tier_set` with payload `(merchant_address, tier)`.
    pub fn set_merchant_tier(
        env: Env,
        admins: Vec<Address>,
        merchant_address: Address,
        tier: MerchantTier,
    ) -> Result<(), PaymentError> {
        storage::bump_instance_ttl(&env);
        if storage::is_paused(&env) { return Err(PaymentError::ContractPaused); }
        helper::require_multi_admin(&env, admins)?;
        let mut merchant = storage::get_merchant(&env, &merchant_address)
            .ok_or(PaymentError::MerchantNotFound)?;
        merchant.tier = tier.clone();
        storage::save_merchant(&env, &merchant);
        env.events().publish(
            (String::from_str(&env, "merchant_tier_set"),),
            (merchant_address, tier),
        );
        Ok(())
    }

    /// Returns the merchant's current KYC / verification tier (MISC-012).
    ///
    /// # Errors
    /// - [`PaymentError::MerchantNotFound`] if the merchant does not exist.
    pub fn get_merchant_tier(env: Env, merchant_address: Address) -> Result<MerchantTier, PaymentError> {
        storage::bump_instance_ttl(&env);
        let merchant = storage::get_merchant(&env, &merchant_address)
            .ok_or(PaymentError::MerchantNotFound)?;
        Ok(merchant.tier)
    }

    /// Enable or disable admin-whitelist mode for merchant registration.
    ///
    /// # Anti-spam mechanism (SEC-003)
    /// When whitelist mode is **enabled**, `register_merchant` requires the
    /// merchant address to be pre-approved by an admin before registration
    /// succeeds. This prevents unrestricted storage spam — an attacker cannot
    /// register unlimited merchants without admin approval, making large-scale
    /// storage-inflation attacks economically and operationally infeasible.
    ///
    /// When disabled (default), any address may register freely. Enable this
    /// mode on mainnet deployments where open registration is not desired.
    ///
    /// # Parameters
    /// - `admins` — Admin addresses satisfying the multi-sig threshold.
    /// - `enabled` — `true` to require pre-approval; `false` for open registration.
    ///
    /// # Errors
    /// - [`PaymentError::Unauthorized`] if the admin multi-sig check fails.
    pub fn set_whitelist_mode(
        env: Env,
        admins: Vec<Address>,
        enabled: bool,
    ) -> Result<(), PaymentError> {
        storage::bump_instance_ttl(&env);
        if storage::is_paused(&env) { return Err(PaymentError::ContractPaused); }
        helper::require_multi_admin(&env, admins)?;
        storage::set_whitelist_enabled(&env, enabled);
        Ok(())
    }

    /// Pre-approve a merchant address for registration when whitelist mode is on.
    ///
    /// Must be called by an admin before the merchant calls `register_merchant`.
    /// Has no effect when whitelist mode is disabled (pre-approval is always
    /// accepted in that case, acting as an early-approval for future use).
    ///
    /// # Parameters
    /// - `admins` — Admin addresses satisfying the multi-sig threshold.
    /// - `merchant_address` — Address to whitelist.
    ///
    /// # Errors
    /// - [`PaymentError::Unauthorized`] if the admin multi-sig check fails.
    pub fn approve_merchant_registration(
        env: Env,
        admins: Vec<Address>,
        merchant_address: Address,
    ) -> Result<(), PaymentError> {
        storage::bump_instance_ttl(&env);
        if storage::is_paused(&env) { return Err(PaymentError::ContractPaused); }
        helper::require_multi_admin(&env, admins)?;
        storage::set_whitelisted(&env, &merchant_address, true);
        Ok(())
    }

    // ── Token allowlist management (SEC-009) ──────────────────────────────────

    /// Enable or disable enforcement of the token allowlist.
    ///
    /// When enabled, any payment whose `order.token` is not on the allowlist
    /// will be rejected with [`PaymentError::TokenNotAllowed`].
    /// When disabled (default), any token contract address is accepted.
    ///
    /// This is a thin wrapper around the `token_allowlist_enforced` feature
    /// flag (see [`Self::set_feature_flag`] and `docs/FEATURE_FLAGS.md`).
    ///
    /// Use `add_allowed_token` to populate the allowlist before enabling it.
    ///
    /// # Errors
    /// - [`PaymentError::Unauthorized`] if the admin multi-sig check fails.
    pub fn set_token_allowlist_mode(
        env: Env,
        admins: Vec<Address>,
        enabled: bool,
    ) -> Result<(), PaymentError> {
        storage::bump_instance_ttl(&env);
        if storage::is_paused(&env) { return Err(PaymentError::ContractPaused); }
        helper::require_multi_admin(&env, admins)?;
        storage::set_token_allowlist_enabled(&env, enabled);
        storage::set_feature_flag(&env, &String::from_str(&env, "token_allowlist_enforced"), enabled);
        env.events().publish(
            (String::from_str(&env, "token_allowlist_mode_set"),),
            enabled,
        );
        Ok(())
    }

    // ── Feature flags (MISC-034) ──────────────────────────────────────────────

    /// Enable or disable a named feature flag without a contract upgrade.
    ///
    /// Feature flags allow staged rollout / A/B testing of contract features.
    /// Flags are stored under [`DataKey::FeatureFlag`] and default to `false`
    /// (disabled) when never set. See `docs/FEATURE_FLAGS.md` for the full
    /// list of flags and their current states.
    ///
    /// Currently recognised flags:
    /// - `subscriptions_enabled` — gates `create_subscription` and
    ///   `process_subscription_payment`.
    /// - `token_allowlist_enforced` — gates token allowlist enforcement in
    ///   payment, batch, multi-sig, and subscription paths.
    ///
    /// # Parameters
    /// - `admins` — Admin addresses satisfying the multi-sig threshold.
    /// - `name` — The flag name.
    /// - `enabled` — `true` to enable the flag, `false` to disable it.
    ///
    /// # Errors
    /// - [`PaymentError::Unauthorized`] if the admin multi-sig check fails.
    ///
    /// # Events
    /// Emits `feature_flag_set` with payload `(name, enabled)`.
    pub fn set_feature_flag(
        env: Env,
        admins: Vec<Address>,
        name: String,
        enabled: bool,
    ) -> Result<(), PaymentError> {
        storage::bump_instance_ttl(&env);
        helper::require_multi_admin(&env, admins)?;
        storage::set_feature_flag(&env, &name, enabled);
        env.events().publish(
            (String::from_str(&env, "feature_flag_set"),),
            (name, enabled),
        );
        Ok(())
    }

    /// Return the current state of a named feature flag.
    ///
    /// Returns `false` for flags that have never been set.
    pub fn get_feature_flag(env: Env, name: String) -> bool {
        storage::bump_instance_ttl(&env);
        storage::get_feature_flag(&env, &name)
    }

    /// Add a token contract address to the admin-managed allowlist.
    ///
    /// Has no effect if the token is already on the allowlist.
    /// The allowlist is only enforced when `set_token_allowlist_mode(true)`
    /// has been called.
    ///
    /// # Errors
    /// - [`PaymentError::Unauthorized`] if the admin multi-sig check fails.
    pub fn add_allowed_token(
        env: Env,
        admins: Vec<Address>,
        token: Address,
    ) -> Result<(), PaymentError> {
        storage::bump_instance_ttl(&env);
        if storage::is_paused(&env) { return Err(PaymentError::ContractPaused); }
        helper::require_multi_admin(&env, admins)?;
        storage::set_token_allowed(&env, &token, true);
        env.events().publish(
            (String::from_str(&env, "token_allowed"),),
            token,
        );
        Ok(())
    }

    /// Remove a token contract address from the admin-managed allowlist.
    ///
    /// After removal, payments using this token will be rejected when the
    /// allowlist is enabled.
    ///
    /// # Errors
    /// - [`PaymentError::Unauthorized`] if the admin multi-sig check fails.
    pub fn remove_allowed_token(
        env: Env,
        admins: Vec<Address>,
        token: Address,
    ) -> Result<(), PaymentError> {
        storage::bump_instance_ttl(&env);
        if storage::is_paused(&env) { return Err(PaymentError::ContractPaused); }
        helper::require_multi_admin(&env, admins)?;
        storage::set_token_allowed(&env, &token, false);
        env.events().publish(
            (String::from_str(&env, "token_removed"),),
            token,
        );
        Ok(())
    }

    /// Returns `true` when `token` is on the allowlist.
    pub fn is_token_allowed(env: Env, token: Address) -> bool {
        storage::bump_instance_ttl(&env);
        storage::is_token_allowed(&env, &token)
    }

    /// Deactivate a merchant, preventing new payments from being processed.
    ///
    /// Can be called by the merchant themselves or by the admin multi-sig.
    ///
    /// # Parameters
    /// - `caller` — The address initiating the deactivation; must be authenticated.
    ///   If `admin_authorizers` is `None`, `caller` must equal `merchant_address`.
    /// - `merchant_address` — The merchant to deactivate.
    /// - `admin_authorizers` — If `Some`, the call is treated as an admin
    ///   action and the provided addresses must satisfy the multi-sig threshold.
    ///   If `None`, `caller` must be the merchant and must authorise the call directly.
    ///
    /// # Events
    /// Emits `merchant_deactivated` with payload `(merchant_address, caller)`.
    ///
    /// # Errors
    /// - [`PaymentError::MerchantNotFound`] if the merchant does not exist.
    /// - [`PaymentError::Unauthorized`] if neither the merchant nor a valid
    ///   admin multi-sig authorises the call.
    pub fn deactivate_merchant(
        env: Env,
        caller: Address,
        merchant_address: Address,
        admin_authorizers: Option<Vec<Address>>,
    ) -> Result<(), PaymentError> {
        storage::bump_instance_ttl(&env);
        if storage::is_paused(&env) { return Err(PaymentError::ContractPaused); }
        if let Some(admins) = admin_authorizers {
            helper::require_multi_admin(&env, admins)?;
        } else {
            caller.require_auth();
            if caller != merchant_address {
                return Err(PaymentError::Unauthorized);
            }
        }
        Self::deactivate_merchant_internal(&env, &merchant_address, &caller)
    }

    /// Deactivate the caller's own merchant account (MISC-035).
    ///
    /// Self-service offboarding: a merchant can close their account without
    /// waiting for an admin to act. The merchant must authenticate the call
    /// and can only deactivate their own account — the address passed as
    /// `merchant_address` is the authenticated caller, so no cross-merchant
    /// deactivation is possible.
    ///
    /// Deactivation marks the merchant inactive (blocking new payments,
    /// subscriptions, and multi-sig initiations) and cancels every currently
    /// `Active` subscription belonging to the merchant. Cancelled
    /// subscriptions can no longer be charged. Existing payment history and
    /// refunds are preserved.
    ///
    /// # Parameters
    /// - `merchant_address` — The merchant deactivating their own account;
    ///   must be authenticated.
    ///
    /// # Events
    /// Emits `merchant_deactivated` with payload
    /// `(merchant_address, merchant_address)`.
    ///
    /// # Errors
    /// - [`PaymentError::ContractPaused`] if the contract is paused.
    /// - [`PaymentError::MerchantNotFound`] if no merchant is registered at
    ///   `merchant_address`.
    pub fn self_deactivate_merchant(
        env: Env,
        merchant_address: Address,
    ) -> Result<(), PaymentError> {
        storage::bump_instance_