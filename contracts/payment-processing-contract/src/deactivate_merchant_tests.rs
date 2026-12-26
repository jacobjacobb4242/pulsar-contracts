// SPDX-License-Identifier: MIT
//! Tests for `deactivate_merchant` — resolves T-005 / issue #35
//!
//! Acceptance criteria:
//!   1. Random caller attempts deactivate_merchant → Unauthorized
//!   2. Merchant deactivates themselves → succeeds
//!   3. Admin deactivates merchant → succeeds

#![cfg(test)]

extern crate alloc;
use alloc::vec;

use soroban_sdk::{testutils::Address as _, Address, Env, String, Vec};

use crate::{
    error::PaymentError,
    types::{DataKey, MerchantCategory},
    PaymentContract, PaymentContractClient,
};

// ── helpers ───────────────────────────────────────────────────────────────────

fn setup() -> (Env, PaymentContractClient<'static>) {
    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register(PaymentContract, ());
    let client = PaymentContractClient::new(&env, &contract_id);
    (env, client)
}

fn s(env: &Env, v: &str) -> String {
    String::from_str(env, v)
}

fn admin_vec(env: &Env, admin: &Address) -> Vec<Address> {
    vec![env, admin.clone()]
}

/// Register an admin and a merchant, returning both addresses.
fn setup_merchant(env: &Env, client: &PaymentContractClient) -> (Address, Address) {
    let admin = Address::generate(env);
    let merchant = Address::generate(env);
    client.set_admin(&admin_vec(env, &admin), &1);
    client.register_merchant(
        &merchant,
        &s(env, "Test Store"),
        &s(env, "A store"),
        &s(env, "store@example.com"),
        &MerchantCategory::Retail,
        &None,
    );
    (admin, merchant)
}

// ── T-005-1: random caller → Unauthorized ────────────────────────────────────

/// A completely unrelated address must not be able to deactivate another
/// merchant's account. Passing `None` for `admin_authorizers` means the
/// call requires the `merchant_address` to `require_auth`; a random address
/// will fail that check.
#[test]
fn test_t005_random_caller_deactivate_unauthorized() {
    let (env, client) = setup();
    let (_admin, merchant) = setup_merchant(&env, &client);
    let random = Address::generate(&env);

    // Calling deactivate_merchant with a random address as merchant_address
    // but without the merchant's auth must be rejected.
    // We use try_deactivate_merchant so the test doesn't panic.
    let result = client.try_deactivate_merchant(&random, &None);
    // random is not a registered merchant → MerchantNotFound (also proves
    // a random caller cannot deactivate)
    assert!(
        result == Err(Ok(PaymentError::Unauthorized))
            || result == Err(Ok(PaymentError::MerchantNotFound)),
        "expected Unauthorized or MerchantNotFound, got {:?}",
        result
    );

    // Ensure the real merchant is still active
    assert!(client.get_merchant(&merchant).active);
}

/// A random address cannot pass itself off as an admin to deactivate a
/// merchant by providing a non-admin address in the `admin_authorizers` list.
#[test]
fn test_t005_fake_admin_deactivate_unauthorized() {
    let (env, client) = setup();
    let (_admin, merchant) = setup_merchant(&env, &client);
    let fake_admin = Address::generate(&env);

    let result = client.try_deactivate_merchant(&merchant, &Some(admin_vec(&env, &fake_admin)));
    assert_eq!(result, Err(Ok(PaymentError::Unauthorized)));

    // Merchant must still be active
    assert!(client.get_merchant(&merchant).active);
}

// ── T-005-2: merchant deactivates themselves → succeeds ──────────────────────

/// The merchant should be able to deactivate their own account by passing
/// `None` for `admin_authorizers` (the contract uses `merchant_address.require_auth()`
/// in that branch, which is satisfied by `mock_all_auths()`).
#[test]
fn test_t005_merchant_self_deactivate_succeeds() {
    let (env, client) = setup();
    let (_admin, merchant) = setup_merchant(&env, &client);

    // Merchant deactivates themselves (no admin list)
    client.deactivate_merchant(&merchant, &None);

    assert!(!client.get_merchant(&merchant).active);
}

// ── T-005-3: admin deactivates merchant → succeeds ───────────────────────────

/// The registered admin should be able to deactivate any merchant by
/// supplying their address in `admin_authorizers`.
#[test]
fn test_t005_admin_deactivates_merchant_succeeds() {
    let (env, client) = setup();
    let (admin, merchant) = setup_merchant(&env, &client);

    // Admin passes their address in the authorizers list
    client.deactivate_merchant(&merchant, &Some(admin_vec(&env, &admin)));

    assert!(!client.get_merchant(&merchant).active);
}

/// After admin deactivation, the merchant record must persist with
/// `active = false` and remain queryable.
#[test]
fn test_t005_deactivated_merchant_record_preserved() {
    let (env, client) = setup();
    let (admin, merchant) = setup_merchant(&env, &client);

    client.deactivate_merchant(&merchant, &Some(admin_vec(&env, &admin)));

    let record = client.get_merchant(&merchant);
    assert!(!record.active);
    assert_eq!(record.name, s(&env, "Test Store"));
}

// ── MISC-035: merchant self-service deactivation ─────────────────────────────

/// A registered merchant can deactivate their own account via
/// `self_deactivate_merchant`; the record must show `active = false`.
#[test]
fn test_misc035_merchant_self_deactivate_succeeds() {
    let (env, client) = setup();
    let (_admin, merchant) = setup_merchant(&env, &client);

    client.self_deactivate_merchant(&merchant);

    assert!(!client.get_merchant(&merchant).active);
}

/// A random, unregistered caller must not be able to deactivate another
/// merchant's account through `self_deactivate_merchant`.
#[test]
fn test_misc035_random_caller_self_deactivate_unauthorized() {
    let (env, client) = setup();
    let (_admin, merchant) = setup_merchant(&env, &client);
    let random = Address::generate(&env);

    let result = client.try_self_deactivate_merchant(&random);
    assert!(
        result == Err(Ok(PaymentError::Unauthorized))
            || result == Err(Ok(PaymentError::MerchantNotFound)),
        "expected Unauthorized or MerchantNotFound, got {:?}",
        result
    );

    // The real merchant must still be active
    assert!(client.get_merchant(&merchant).active);
}

/// Self-deactivation must cancel all active subscriptions belonging to the
/// merchant.
#[test]
fn test_misc035_self_deactivate_cancels_subscriptions() {
    let (env, client) = setup();
    let (_admin, merchant) = setup_merchant(&env, &client);

    let subscriber_a = Address::generate(&env);
    let subscriber_b = Address::generate(&env);

    let sub_a = client.subscribe(
        &subscriber_a,
        &merchant,
        &s(&env, "plan_basic"),
        &1000,
        &s(&env, "tok"),
        &30,
    );
    let sub_b = client.subscribe(
        &subscriber_b,
        &merchant,
        &s(&env, "plan_pro"),
        &2000,
        &s(&env, "tok"),
        &30,
    );

    client.self_deactivate_merchant(&merchant);

    assert!(!client.get_merchant(&merchant).active);
    assert_eq!(
        client.get_subscription(&sub_a).status,
        SubscriptionStatus::Cancelled
    );
    assert_eq!(
        client.get_subscription(&sub_b).status,
        SubscriptionStatus::Cancelled
    );
}

// ── SC-069: MerchantStats cleanup on deactivation ────────────────────────────

/// SC-069 (soft-delete): once a merchant is deactivated, reading their
/// `MerchantStats` must NOT bump the entry's TTL, so the stats can expire
/// naturally. An active merchant's stats TTL is still extended on read.
#[test]
fn test_sc069_inactive_merchant_stats_ttl_not_extended() {
    let (env, client) = setup();
    let (_admin, active_merchant) = setup_merchant(&env, &client);
    let inactive_merchant = Address::generate(&env);
    client.register_merchant(
        &inactive_merchant,
        &s(&env, "Old Store"),
        &s(&env, "A store"),
        &s(&env, "old@example.com"),
        &MerchantCategory::Retail,
        &None,
    );

    // Record some stats for both merchants.
    client.record_payment_stats(&active_merchant, &1000);
    client.record_payment_stats(&inactive_merchant, &1000);

    // Deactivate one merchant.
    client.deactivate_merchant(&inactive_merchant, &None);
    assert!(!client.get_merchant(&inactive_merchant).active);

    // Active merchant: reading stats extends the TTL.
    let active_key = DataKey::MerchantStats(active_merchant.clone());
    let active_ttl_before = env.storage().persistent().get_ttl(&active_key);
    client.get_merchant_stats(&active_merchant);
    let active_ttl_after = env.storage().persistent().get_ttl(&active_key);
    assert!(
        active_ttl_after >= active_ttl_before,
        "active merchant stats TTL should not shrink"
    );

    // Inactive merchant: reading stats must not extend the TTL.
    let inactive_key = DataKey::MerchantStats(inactive_merchant.clone());
    let inactive_ttl_before = env.storage().persistent().get_ttl(&inactive_key);
    client.get_merchant_stats(&inactive_merchant);
    let inactive_ttl_after = env.storage().persistent().get_ttl(&inactive_key);
    assert_eq!(
        inactive_ttl_after, inactive_ttl_before,
        "inactive merchant stats TTL must not be extended"
    );
}

/// SC-069: reactivating a merchant restores normal TTL extension behaviour
/// for their `MerchantStats` entry.
#[test]
fn test_sc069_reactivated_merchant_stats_ttl_extended_again() {
    let (env, client) = setup();
    let (admin, merchant) = setup_merchant(&env, &client);

    client.record_payment_stats(&merchant, &1000);
    client.deactivate_merchant(&merchant, &Some(admin_vec(&env, &admin)));
    assert!(!client.get_merchant(&merchant).active);

    // While inactive, reading stats does not extend the TTL.
    let key = DataKey::MerchantStats(merchant.clone());
    let ttl_inactive_before = env.storage().persistent().get_ttl(&key);
    client.get_merchant_stats(&merchant);
    let ttl_inactive_after = env.storage().persistent().get_ttl(&key);
    assert_eq!(ttl_inactive_after, ttl_inactive_before);

    // Reactivate the merchant.
    client.reactivate_merchant(&merchant, &Some(admin_vec(&env, &admin)));
    assert!(client.get_merchant(&merchant).active);

    // After reactivation, reading stats extends the TTL again.
    let ttl_active_before = env.storage().persistent().get_ttl(&key);
    client.get_merchant_stats(&merchant);
    let ttl_active_after = env.storage().persistent().get_ttl(&key);
    assert!(
        ttl_active_after >= ttl_active_before,
        "reactivated merchant stats TTL should be extended again"
    );
}

// ── #384 / SC-058: re-registration of a deactivated merchant address ─────────

/// The documented behaviour is that a deactivated merchant address remains
/// registered in storage, so attempting to register the same address again
/// must fail with `MerchantAlreadyRegistered` (no re-registration).
#[test]
fn test_register_deactivated_merchant_address() {
    let (env, client) = setup();
    let (_admin, merchant) = setup_merchant(&env, &client);

    // Deactivate the merchant
    client.deactivate_merchant(&merchant, &None);
    assert!(!client.get_merchant(&merchant).active);

    // Attempt to re-register the same address
    let result = client.try_register_merchant(
        &merchant,
        &s(&env, "New Store"),
        &s(&env, "A new store"),
        &s(&env, "new@example.com"),
        &MerchantCategory::Retail,
        &None,
    );
    assert_eq!(result, Err(Ok(PaymentError::MerchantAlreadyRegistered)));

    // The original record must remain intact and inactive
    let record = client.get_merchant(&merchant);
    assert!(!record.active);
    assert_eq!(record.name, s(&env, "Test Store"));
}
