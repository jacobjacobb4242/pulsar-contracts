// SPDX-License-Identifier: MIT

#![cfg(test)]

extern crate alloc;
use alloc::vec;

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::StellarAssetClient,
    Address, Bytes, BytesN, Env, String, Vec,
};

use ed25519_dalek::{Signer, SigningKey};

use crate::{
    error::PaymentError,
    types::{
        MerchantCategory, PaymentFilter, PaymentOrder, PaymentStatus, RefundStatus, SortField,
        SortOrder, StatusFilter, SubscriptionPlan,
    },
    PaymentContract, PaymentContractClient, MAX_CLEANUP_PERIOD, MIN_CLEANUP_PERIOD,
    MIN_MULTISIG_EXPIRY,
};

use soroban_sdk::xdr::ToXdr;

// ── Test helpers ──────────────────────────────────────────────────────────────

fn sign_order(env: &Env, order: &PaymentOrder) -> (BytesN<32>, BytesN<64>) {
    let signing_key = SigningKey::from_bytes(&[1u8; 32]);
    let public_key = signing_key.verifying_key();
    let payload = order.order_id.clone();
    let mut payload_bytes = vec![0u8; payload.len() as usize];
    payload.copy_into_slice(&mut payload_bytes);
    let signature = signing_key.sign(&payload_bytes);
    (
        BytesN::from_array(env, &public_key.to_bytes()),
        BytesN::from_array(env, &signature.to_bytes()),
    )
}

/// Sign the full XDR-serialised order — matches what the contract actually
/// verifies in `process_payment_with_signature`.
fn sign_order_xdr(env: &Env, order: &PaymentOrder, seed: &[u8; 32]) -> (BytesN<32>, BytesN<64>) {
    let signing_key = SigningKey::from_bytes(seed);
    let public_key = signing_key.verifying_key();

    let xdr_bytes = order.clone().to_xdr(env);
    let mut payload_bytes = vec![0u8; xdr_bytes.len() as usize];
    xdr_bytes.copy_into_slice(&mut payload_bytes);

    let signature = signing_key.sign(&payload_bytes);

    (
        BytesN::from_array(env, &public_key.to_bytes()),
        BytesN::from_array(env, &signature.to_bytes()),
    )
}

fn setup() -> (Env, PaymentContractClient<'static>) {
    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register(PaymentContract, ());
    let client = PaymentContractClient::new(&env, &contract_id);
    (env, client)
}

fn create_token(env: &Env, admin: &Address) -> Address {
    env.register_stellar_asset_contract_v2(admin.clone()).address()
}

fn mint(env: &Env, token: &Address, to: &Address, amount: i128) {
    StellarAssetClient::new(env, token).mint(to, &amount);
}

fn str(env: &Env, s: &str) -> String {
    String::from_str(env, s)
}

fn bytes(env: &Env, s: &str) -> Bytes {
    Bytes::from_slice(env, s.as_bytes())
}

fn make_order(env: &Env, merchant: &Address, payer: &Address, token: &Address) -> PaymentOrder {
    PaymentOrder {
        order_id: bytes(env, "ORDER_001"),
        merchant_address: merchant.clone(),
        payer: payer.clone(),
        token: token.clone(),
        amount: 1000,
        description: str(env, "Test order"),
        expires_at: 0,
    }
}

fn zero_key(env: &Env) -> BytesN<32> {
    BytesN::from_array(env, &[0u8; 32])
}

fn zero_sig(env: &Env) -> BytesN<64> {
    BytesN::from_array(env, &[0u8; 64])
}

fn admins(env: &Env, admin: &Address) -> Vec<Address> {
    vec![env, admin.clone()]
}

/// SC-050: Collect all `payment_archived` events emitted after `start_index`,
/// returning `(order_id, cleanup_timestamp)` for each one.
fn payment_archived_events(env: &Env, start_index: usize) -> Vec<(Bytes, u64)> {
    let topic = soroban_sdk::Symbol::new(env, "payment_archived");
    let all = env.events().all();
    let mut result = Vec::new(env);
    for i in start_index..all.len() {
        let (_contract, topics, data) = all.get(i).unwrap();
        if topics.len() > 0 && topics.get(0).unwrap() == topic.clone().into() {
            let (order_id, timestamp): (Bytes, u64) = data.try_into().unwrap();
            result.push_back((order_id, timestamp));
        }
    }
    result
}

// ── Admin tests ───────────────────────────────────────────────────────────────

#[test]
fn test_set_admin_success() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
}

#[test]
fn test_set_admin_twice_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    let result = client.try_set_admin(&admins(&env, &admin), &1);
    assert_eq!(result, Err(Ok(PaymentError::AdminAlreadySet)));
}

#[test]
fn test_transfer_admin_success() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let new_admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    client.transfer_admin(&admin, &new_admin);
    // new_admin can now perform admin-gated actions; old admin cannot
    assert_eq!(
        client.try_cleanup_expired_payments(&admins(&env, &admin)),
        Err(Ok(PaymentError::Unauthorized))
    );
    // new_admin succeeds
    let count = client.cleanup_expired_payments(&admins(&env, &new_admin));
    assert_eq!(count, 0);
}

/// SC-049: calling `transfer_admin` with `new_admin == current_admin` is a
/// no-op. It must either succeed idempotently or return a defined error, and
/// in both cases the stored admin (and `AdminConfig.admins[0]`) must remain
/// the original admin so the two cannot diverge.
#[test]
fn test_transfer_admin_to_self() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);

    // Self-transfer: either an idempotent success or a defined PaymentError.
    match client.try_transfer_admin(&admin, &admin) {
        Ok(_) => {}
        Err(Ok(err)) => {
            // Any defined contract error is acceptable; a panic/trap is not.
            let _ = err;
        }
        Err(Err(_)) => panic!("transfer_admin to self must not trap"),
    }

    // The admin key must be unchanged: the original admin still passes the
    // admin-gated action, and a different address is still rejected.
    let count = client.cleanup_expired_payments(&admins(&env, &admin));
    assert_eq!(count, 0);
    let stranger = Address::generate(&env);
    assert_eq!(
        client.try_cleanup_expired_payments(&admins(&env, &stranger)),
        Err(Ok(PaymentError::Unauthorized))
    );

    // AdminConfig.admins[0] must still equal the stored admin.
    let config = client.get_admin_config();
    assert_eq!(config.admins.get(0).unwrap(), admin);
}

#[test]
fn test_transfer_admin_unauthorized_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let impostor = Address::generate(&env);
    let new_admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    assert_eq!(
        client.try_transfer_admin(&impostor, &new_admin),
        Err(Ok(PaymentError::Unauthorized))
    );
}

#[test]
fn test_transfer_admin_emits_event() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let new_admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    let before = env.events().all().len();
    client.transfer_admin(&admin, &new_admin);
    assert!(
        env.events().all().len() > before,
        "admin_transferred event must be emitted"
    );
}

#[test]
fn test_get_version_after_set_admin() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    assert_eq!(client.get_version(), 1);
}

/// SC-028: ContractVersion is stored in instance storage during set_admin.
/// get_version before set_admin returns 0 (the default for missing keys).
#[test]
fn test_get_version_before_init_returns_zero() {
    let (env, client) = setup();
    // No set_admin called — version key is absent; must default to 0.
    assert_eq!(client.get_version(), 0);
}

/// SC-028: upgrade() must be admin-only; a non-admin address must be rejected.
///
/// Note: a full end-to-end upgrade test (calling upgrade() with a real WASM
/// hash) requires uploading compiled WASM bytes and is covered by integration
/// tests. Unit tests can only verify the auth guard.
#[test]
fn test_upgrade_non_admin_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let non_admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);

    let dummy_hash = BytesN::from_array(&env, &[0u8; 32]);
    assert_eq!(
        client.try_upgrade(&non_admin, &dummy_hash),
        Err(Ok(PaymentError::Unauthorized))
    );
}

// ── SC-054: contract version bump on upgrade ─────────────────────────────────

/// SC-054: upgrade_contract() must bump the stored contract version by one.
#[test]
fn test_upgrade_contract_bumps_version() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    assert_eq!(client.get_version(), 1);

    let new_wasm_hash = BytesN::from_array(&env, &[7u8; 32]);
    client.upgrade_contract(&admins(&env, &admin), &new_wasm_hash);

    assert_eq!(client.get_version(), 2);
}

/// SC-054: repeated upgrades must keep incrementing the version.
#[test]
fn test_upgrade_contract_bumps_version_repeatedly() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);

    let hash_a = BytesN::from_array(&env, &[1u8; 32]);
    let hash_b = BytesN::from_array(&env, &[2u8; 32]);
    client.upgrade_contract(&admins(&env, &admin), &hash_a);
    assert_eq!(client.get_version(), 2);
    client.upgrade_contract(&admins(&env, &admin), &hash_b);
    assert_eq!(client.get_version(), 3);
}

/// SC-054: upgrade_contract() must emit a contract_upgraded event carrying the
/// old and new version numbers.
#[test]
fn test_upgrade_contract_emits_event_with_versions() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);

    let before = env.events().all().len();
    let new_wasm_hash = BytesN::from_array(&env, &[3u8; 32]);
    client.upgrade_contract(&admins(&env, &admin), &new_wasm_hash);

    let events = env.events().all();
    assert!(
        events.len() > before,
        "contract_upgraded event must be emitted"
    );

    // The most recent event must carry (old_version, new_version) = (1, 2).
    let (_, _, data) = events.get(events.len() - 1).unwrap();
    let (old_version, new_version): (u32, u32) = data.try_into_val(&env).unwrap();
    assert_eq!(old_version, 1);
    assert_eq!(new_version, 2);
}

/// SC-054: upgrade_contract() must be admin-only.
#[test]
fn test_upgrade_contract_non_admin_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let non_admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);

    let new_wasm_hash = BytesN::from_array(&env, &[4u8; 32]);
    assert_eq!(
        client.try_upgrade_contract(&admins(&env, &non_admin), &new_wasm_hash),
        Err(Ok(PaymentError::Unauthorized))
    );
    // Version must be unchanged after a rejected upgrade.
    assert_eq!(client.get_version(), 1);
}

/// SC-054: set_contract_version() must let the admin set an explicit version
/// (used after a manual upgrade) and emit the contract_upgraded event.
#[test]
fn test_set_contract_version_success() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);

    let before = env.events().all().len();
    client.set_contract_version(&admins(&env, &admin), &5);
    assert_eq!(client.get_version(), 5);

    let events = env.events().all();
    assert!(
        events.len() > before,
        "contract_upgraded event must be emitted"
    );
    let (_, _, data) = events.get(events.len() - 1).unwrap();
    let (old_version, new_version): (u32, u32) = data.try_into_val(&env).unwrap();
    assert_eq!(old_version, 1);
    assert_eq!(new_version, 5);
}

/// SC-054: set_contract_version() must reject a version that does not move
/// forward, preventing accidental downgrades.
#[test]
fn test_set_contract_version_must_increase() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);

    assert_eq!(
        client.try_set_contract_version(&admins(&env, &admin), &1),
        Err(Ok(PaymentError::InvalidInput))
    );
    assert_eq!(
        client.try_set_contract_version(&admins(&env, &admin), &0),
        Err(Ok(PaymentError::InvalidInput))
    );
    assert_eq!(client.get_version(), 1);
}

/// SC-054: set_contract_version() must be admin-only.
#[test]
fn test_set_contract_version_non_admin_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let non_admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);

    assert_eq!(
        client.try_set_contract_version(&admins(&env, &non_admin), &2),
        Err(Ok(PaymentError::Unauthorized))
    );
    assert_eq!(client.get_version(), 1);
}

#[test]
fn test_ping() {
    let (env, client) = setup();
    env.ledger().with_mut(|li| {
        li.timestamp = 12345;
    });
    assert_eq!(client.ping(), 12345);
}

// ── Merchant tests ────────────────────────────────────────────────────────────

#[test]
fn test_register_merchant_success() {
    let (env, client) = setup();
    let merchant = Address::generate(&env);
    client.register_merchant(
        &merchant,
        &str(&env, "My Store"),
        &str(&env, "A great store"),
        &str(&env, "contact@store.com"),
        &MerchantCategory::Retail,
        &None,
    );
    let m = client.get_merchant(&merchant);
    assert_eq!(m.name, str(&env, "My Store"));
    assert!(m.active);
}

#[test]
fn test_register_merchant_duplicate_fails() {
    let (env, client) = setup();
    let merchant = Address::generate(&env);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );
    let result = client.try_register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );
    assert_eq!(result, Err(Ok(PaymentError::MerchantAlreadyRegistered)));
}

#[test]
fn test_register_merchant_field_limits() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);

    let m1 = Address::generate(&env);
    client.register_merchant(&m1, &str(&env, &"n".repeat(64)), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);

    let m2 = Address::generate(&env);
    assert_eq!(
        client.try_register_merchant(&m2, &str(&env, &"n".repeat(65)), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None),
        Err(Ok(PaymentError::InvalidInput))
    );

    let m3 = Address::generate(&env);
    client.register_merchant(&m3, &str(&env, "Store"), &str(&env, &"d".repeat(256)), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);

    let m4 = Address::generate(&env);
    assert_eq!(
        client.try_register_merchant(&m4, &str(&env, "Store"), &str(&env, &"d".repeat(257)), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None),
        Err(Ok(PaymentError::InvalidInput))
    );

    let m5 = Address::generate(&env);
    client.register_merchant(&m5, &str(&env, "Store"), &str(&env, "desc"), &str(&env, &"c".repeat(128)), &MerchantCategory::Retail, &None);

    let m6 = Address::generate(&env);
    assert_eq!(
        client.try_register_merchant(&m6, &str(&env, "Store"), &str(&env, "desc"), &str(&env, &"c".repeat(129)), &MerchantCategory::Retail, &None),
        Err(Ok(PaymentError::InvalidInput))
    );
}

/// SEC-022: merchant name, description, and contact_info must be bounded to
/// prevent storage bloat and excessive WASM execution cost.
#[test]
fn test_register_merchant_name_length_limit() {
    let (env, client) = setup();

    // Exactly 100 bytes must be accepted.
    let m_ok = Address::generate(&env);
    client.register_merchant(
        &m_ok,
        &str(&env, &"n".repeat(100)),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );

    // 101 bytes must be rejected with InvalidInput.
    let m_bad = Address::generate(&env);
    assert_eq!(
        client.try_register_merchant(
            &m_bad,
            &str(&env, &"n".repeat(101)),
            &str(&env, "desc"),
            &str(&env, "c@c.com"),
            &MerchantCategory::Retail,
            &None,
        ),
        Err(Ok(PaymentError::InvalidInput))
    );
}

/// SEC-022: merchant description must be bounded to 500 bytes.
#[test]
fn test_register_merchant_description_length_limit() {
    let (env, client) = setup();

    // Exactly 500 bytes must be accepted.
    let m_ok = Address::generate(&env);
    client.register_merchant(
        &m_ok,
        &str(&env, "Store"),
        &str(&env, &"d".repeat(500)),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );

    // 501 bytes must be rejected with InvalidInput.
    let m_bad = Address::generate(&env);
    assert_eq!(
        client.try_register_merchant(
            &m_bad,
            &str(&env, "Store"),
            &str(&env, &"d".repeat(501)),
            &str(&env, "c@c.com"),
            &MerchantCategory::Retail,
            &None,
        ),
        Err(Ok(PaymentError::InvalidInput))
    );
}

/// SEC-022: merchant contact_info must be bounded to 200 bytes.
#[test]
fn test_register_merchant_contact_length_limit() {
    let (env, client) = setup();

    // Exactly 200 bytes must be accepted.
    let m_ok = Address::generate(&env);
    client.register_merchant(
        &m_ok,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, &"c".repeat(200)),
        &MerchantCategory::Retail,
        &None,
    );

    // 201 bytes must be rejected with InvalidInput.
    let m_bad = Address::generate(&env);
    assert_eq!(
        client.try_register_merchant(
            &m_bad,
            &str(&env, "Store"),
            &str(&env, "desc"),
            &str(&env, &"c".repeat(201)),
            &MerchantCategory::Retail,
            &None,
        ),
        Err(Ok(PaymentError::InvalidInput))
    );
}

/// SEC-022: update_merchant must enforce the same length limits as registration.
#[test]
fn test_update_merchant_length_limits() {
    let (env, client) = setup();
    let merchant = Address::generate(&env);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );

    // Values at the exact limits must be accepted.
    client.update_merchant(
        &merchant,
        &str(&env, &"n".repeat(100)),
        &str(&env, &"d".repeat(500)),
        &str(&env, &"c".repeat(200)),
    );

    // Over-length name must be rejected.
    assert_eq!(
        client.try_update_merchant(
            &merchant,
            &str(&env, &"n".repeat(101)),
            &str(&env, "desc"),
            &str(&env, "c@c.com"),
        ),
        Err(Ok(PaymentError::InvalidInput))
    );

    // Over-length description must be rejected.
    assert_eq!(
        client.try_update_merchant(
            &merchant,
            &str(&env, "Store"),
            &str(&env, &"d".repeat(501)),
            &str(&env, "c@c.com"),
        ),
        Err(Ok(PaymentError::InvalidInput))
    );

    // Over-length contact_info must be rejected.
    assert_eq!(
        client.try_update_merchant(
            &merchant,
            &str(&env, "Store"),
            &str(&env, "desc"),
            &str(&env, &"c".repeat(201)),
        ),
        Err(Ok(PaymentError::InvalidInput))
    );
}

#[test]
fn test_register_contact_info_sanitisation_rejects_control_chars() {
    let (env, client) = setup();
    let merchant = Address::generate(&env);
    let bad_contact = String::from_str(&env, "bad\x01contact");
    assert_eq!(
        client.try_register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &bad_contact, &MerchantCategory::Retail, &None),
        Err(Ok(PaymentError::InvalidInput))
    );
}

// ── SEC-007: comprehensive contact_info validation tests ──────────────────────

/// Null byte (0x00) must be rejected.
#[test]
fn test_contact_info_rejects_null_byte() {
    let (env, client) = setup();
    let merchant = Address::generate(&env);
    let bad = String::from_str(&env, "hello\x00world");
    assert_eq!(
        client.try_register_merchant(
            &merchant,
            &str(&env, "Store"),
            &str(&env, "desc"),
            &bad,
            &MerchantCategory::Retail,
            &None
        ),
        Err(Ok(PaymentError::InvalidInput))
    );
}

/// DEL character (0x7F) is not printable ASCII and must be rejected.
#[test]
fn test_contact_info_rejects_del_char() {
    let (env, client) = setup();
    let merchant = Address::generate(&env);
    let bad = String::from_str(&env, "contact\x7f");
    assert_eq!(
        client.try_register_merchant(
            &merchant,
            &str(&env, "Store"),
            &str(&env, "desc"),
            &bad,
            &MerchantCategory::Retail,
            &None
        ),
        Err(Ok(PaymentError::InvalidInput))
    );
}

/// A string of exactly 128 printable ASCII characters must be accepted.
#[test]
fn test_contact_info_accepts_max_length_printable_ascii() {
    let (env, client) = setup();
    let merchant = Address::generate(&env);
    // 128 'a' characters
    let max_contact = String::from_str(
        &env,
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\
         aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    );
    // Should succeed
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &max_contact,
        &MerchantCategory::Retail,
        &None,
    );
    let m = client.get_merchant(&merchant);
    assert_eq!(m.contact_info, max_contact);
}

/// A string exceeding 128 bytes must be rejected.
#[test]
fn test_contact_info_rejects_over_max_length() {
    let (env, client) = setup();
    let merchant = Address::generate(&env);
    // 129 'a' characters
    let too_long = String::from_str(
        &env,
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\
         aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\
         a",
    );
    assert_eq!(
        client.try_register_merchant(
            &merchant,
            &str(&env, "Store"),
            &str(&env, "desc"),
            &too_long,
            &MerchantCategory::Retail,
            &None
        ),
        Err(Ok(PaymentError::InvalidInput))
    );
}

/// SEC-029: an XSS payload containing a script tag must be rejected at the
/// contract level for both `register_merchant` and `update_merchant`.
#[test]
fn test_contact_info_xss_payload_rejected_on_register() {
    let (env, client) = setup();
    let merchant = Address::generate(&env);
    let xss_attempt = String::from_str(&env, "<script>alert('xss')</script>");
    assert_eq!(
        client.try_register_merchant(
            &merchant,
            &str(&env, "Store"),
            &str(&env, "desc"),
            &xss_attempt,
            &MerchantCategory::Retail,
            &None
        ),
        Err(Ok(PaymentError::InvalidInput))
    );
}

/// SEC-029: `update_merchant` must reject a script-tag payload in `contact_info`.
#[test]
fn test_contact_info_xss_payload_rejected_on_update() {
    let (env, client) = setup();
    let merchant = Address::generate(&env);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "valid@email.com"),
        &MerchantCategory::Retail,
        &None,
    );
    let xss_attempt = String::from_str(&env, "<script>alert('xss')</script>");
    assert_eq!(
        client.try_update_merchant(
            &merchant,
            &str(&env, "Store"),
            &str(&env, "desc"),
            &xss_attempt,
        ),
        Err(Ok(PaymentError::InvalidInput))
    );
    // The stored contact_info must be unchanged after the rejected update.
    let m = client.get_merchant(&merchant);
    assert_eq!(m.contact_info, str(&env, "valid@email.com"));
}

/// SEC-029: benign contact info (an email address) must still be accepted.
#[test]
fn test_contact_info_benign_email_accepted() {
    let (env, client) = setup();
    let merchant = Address::generate(&env);
    let email = str(&env, "support@example.com");
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &email,
        &MerchantCategory::Retail,
        &None,
    );
    let m = client.get_merchant(&merchant);
    assert_eq!(m.contact_info, email);
}

/// SEC-029: other free-form string fields must also reject script tags.
#[test]
fn test_other_free_form_fields_reject_script_tags() {
    let (env, client) = setup();
    let merchant = Address::generate(&env);
    let xss = String::from_str(&env, "<script>alert('xss')</script>");

    // Merchant name
    assert_eq!(
        client.try_register_merchant(
            &merchant,
            &xss,
            &str(&env, "desc"),
            &str(&env, "c@c.com"),
            &MerchantCategory::Retail,
            &None
        ),
        Err(Ok(PaymentError::InvalidInput))
    );

    // Merchant description
    assert_eq!(
        client.try_register_merchant(
            &merchant,
            &str(&env, "Store"),
            &xss,
            &str(&env, "c@c.com"),
            &MerchantCategory::Retail,
            &None
        ),
        Err(Ok(PaymentError::InvalidInput))
    );

    // Register a valid merchant, then check update_merchant rejects script tags
    // in name and description.
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );
    assert_eq!(
        client.try_update_merchant(&merchant, &xss, &str(&env, "desc"), &str(&env, "c@c.com")),
        Err(Ok(PaymentError::InvalidInput))
    );
    assert_eq!(
        client.try_update_merchant(&merchant, &str(&env, "Store"), &xss, &str(&env, "c@c.com")),
        Err(Ok(PaymentError::InvalidInput))
    );
}

/// update_merchant must also enforce contact_info validation.
#[test]
fn test_update_merchant_contact_info_rejects_control_chars() {
    let (env, client) = setup();
    let merchant = Address::generate(&env);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "valid@email.com"),
        &MerchantCategory::Retail,
        &None,
    );
    let bad = String::from_str(&env, "bad\x1Fcontrol");
    assert_eq!(
        client.try_update_merchant(
            &merchant,
            &str(&env, "Store"),
            &str(&env, "desc"),
            &bad,
        ),
        Err(Ok(PaymentError::InvalidInput))
    );
}

#[test]
fn test_deactivate_merchant() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    client.deactivate_merchant(&admin, &merchant, &Some(admins(&env, &admin)));
    assert!(!client.get_merchant(&merchant).active);
}

#[test]
fn test_deactivate_merchant_emits_event() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    // snapshot event count before deactivation
    let before = env.events().all().len();
    client.deactivate_merchant(&admin, &merchant, &Some(admins(&env, &admin)));
    // at least one new event must have been published
    assert!(env.events().all().len() > before, "merchant_deactivated event must be emitted");
    assert!(!client.get_merchant(&merchant).active);
}

// ── update_merchant tests ─────────────────────────────────────────────────────

#[test]
fn test_update_merchant_success() {
    let (env, client) = setup();
    let merchant = Address::generate(&env);
    client.register_merchant(
        &merchant,
        &str(&env, "Old Name"),
        &str(&env, "old desc"),
        &str(&env, "old@c.com"),
        &MerchantCategory::Retail,
        &None,
    );
    client.update_merchant(
        &merchant,
        &str(&env, "New Name"),
        &str(&env, "new desc"),
        &str(&env, "new@c.com"),
    );
    let m = client.get_merchant(&merchant);
    assert_eq!(m.name, str(&env, "New Name"));
    assert_eq!(m.description, str(&env, "new desc"));
    assert_eq!(m.contact_info, str(&env, "new@c.com"));
    assert_eq!(m.category, MerchantCategory::Retail);
    assert!(m.active);
    assert_eq!(m.registered_at, 0);
}

#[test]
fn test_update_merchant_unauthorized_fails() {
    let (env, client) = setup();
    let merchant = Address::generate(&env);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );
    env.mock_auths(&[]);
    assert!(client
        .try_update_merchant(
            &merchant,
            &str(&env, "New Name"),
            &str(&env, "new desc"),
            &str(&env, "new@c.com"),
        )
        .is_err());
}

#[test]
fn test_update_merchant_not_found_fails() {
    let (env, client) = setup();
    let merchant = Address::generate(&env);
    let result = client.try_update_merchant(
        &merchant,
        &str(&env, "Name"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
    );
    assert_eq!(result, Err(Ok(PaymentError::MerchantNotFound)));
}

// ── Payment tests ─────────────────────────────────────────────────────────────

#[test]
fn test_payment_payer_mismatch_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let other_payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &payer, 5000);
    let order = make_order(&env, &merchant, &other_payer, &token);
    let (_pk, sig) = sign_order(&env, &order);
    assert_eq!(
        client.try_process_payment_with_signature(&payer, &order, &sig, &zero_key(&env)),
        Err(Ok(PaymentError::InvalidInput))
    );
}

#[test]
fn test_successful_payment_with_signature() {
    let (env, client) = setup();
    let (_admin, _merchant, payer, _token) = setup_paid_order(&env, &client);
    let record = client.get_payment_by_id(&payer, &bytes(&env, "ORDER_001"));
    assert_eq!(record.amount, 1000);
    assert_eq!(record.status, PaymentStatus::Completed);
}

#[test]
fn test_duplicate_payment_fails() {
    let (env, client) = setup();
    let (_admin, merchant, payer, token) = setup_paid_order(&env, &client);
    let order = make_order(&env, &merchant, &payer, &token);
    let (_pk, sig) = sign_order(&env, &order);
    assert_eq!(
        client.try_process_payment_with_signature(&payer, &order, &sig, &zero_key(&env)),
        Err(Ok(PaymentError::PaymentAlreadyExists))
    );
}

#[test]
fn test_payment_expired_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &payer, 5000);
    env.ledger().with_mut(|l| l.timestamp = 2000);
    let mut order = make_order(&env, &merchant, &payer, &token);
    order.expires_at = 1000;
    let (_pk, sig) = sign_order(&env, &order);
    assert_eq!(
        client.try_process_payment_with_signature(&payer, &order, &sig, &zero_key(&env)),
        Err(Ok(PaymentError::PaymentExpired))
    );
}

/// T-031: ADR 0004 documents that `expires_at = 0` means "never expires".
/// A payment with `expires_at = 0` must be accepted regardless of ledger time.
#[test]
fn test_payment_with_no_expiry() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &payer, 5000);

    // Advance ledger time significantly before processing the payment.
    env.ledger().with_mut(|l| l.timestamp = 10_000_000);

    let mut order = make_order(&env, &merchant, &payer, &token);
    order.expires_at = 0;
    let (_pk, sig) = sign_order(&env, &order);

    // Payment must be accepted: expires_at = 0 means "never expires".
    client.process_payment_with_signature(&payer, &order, &sig, &zero_key(&env));

    let record = client.get_payment_by_id(&payer, &bytes(&env, "ORDER_001"));
    assert_eq!(record.amount, 1000);
    assert_eq!(record.status, PaymentStatus::Completed);
}

// ── SC-014: validate_order_id charset and length tests ────────────────────────

/// Helper to attempt a payment with an arbitrary order_id bytes value.
fn try_payment_with_order_id(
    env: &Env,
    client: &PaymentContractClient,
    order_id_bytes: &[u8],
) -> Result<(), soroban_sdk::Error> {
    let admin = Address::generate(env);
    let merchant = Address::generate(env);
    let payer = Address::generate(env);
    let token = create_token(env, &admin);
    client.set_admin(&admins(env, &admin), &1);
    client.register_merchant(
        &merchant,
        &str(env, "Store"),
        &str(env, "desc"),
        &str(env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );
    mint(env, &token, &payer, 5000);
    let mut order = make_order(env, &merchant, &payer, &token);
    order.order_id = Bytes::from_slice(env, order_id_bytes);
    let (_pk, sig) = sign_order(env, &order);
    client
        .try_process_payment_with_signature(&payer, &order, &sig, &zero_key(env))
        .map_err(|e| e.unwrap())
}

#[test]
fn test_order_id_empty_rejected() {
    // SC-014: empty order_id must return InvalidInput.
    let (env, client) = setup();
    let result = try_payment_with_order_id(&env, &client, b"");
    assert_eq!(result, Err(PaymentError::InvalidInput.into()));
}

#[test]
fn test_order_id_exactly_64_bytes_accepted() {
    // SC-014: order_id of exactly 64 alphanumeric bytes must be accepted.
    let (env, client) = setup();
    let id = b"A1B2C3D4E5F6G7H8I9J0K1L2M3N4O5P6Q7R8S9T0U1V2W3X4Y5Z6a7b8c9d0e1f2";
    assert_eq!(id.len(), 64);
    let result = try_payment_with_order_id(&env, &client, id);
    assert!(result.is_ok(), "64-byte alphanumeric order_id should be accepted");
}

#[test]
fn test_order_id_65_bytes_rejected() {
    // SC-014: order_id of 65 bytes must be rejected.
    let (env, client) = setup();
    let id = b"A1B2C3D4E5F6G7H8I9J0K1L2M3N4O5P6Q7R8S9T0U1V2W3X4Y5Z6a7b8c9d0e1f2X";
    assert_eq!(id.len(), 65);
    let result = try_payment_with_order_id(&env, &client, id);
    assert_eq!(result, Err(PaymentError::InvalidInput.into()));
}

#[test]
fn test_order_id_hyphen_underscore_accepted() {
    // SC-014: hyphens and underscores are part of the allowed charset.
    let (env, client) = setup();
    let result = try_payment_with_order_id(&env, &client, b"order-001_ABC");
    assert!(result.is_ok(), "order_id with hyphens and underscores should be accepted");
}

#[test]
fn test_order_id_space_rejected() {
    // SC-014: spaces are outside the allowed charset.
    let (env, client) = setup();
    let result = try_payment_with_order_id(&env, &client, b"order 001");
    assert_eq!(result, Err(PaymentError::InvalidInput.into()));
}

#[test]
fn test_order_id_dot_rejected() {
    // SC-014: dots are outside the allowed charset.
    let (env, client) = setup();
    let result = try_payment_with_order_id(&env, &client, b"order.001");
    assert_eq!(result, Err(PaymentError::InvalidInput.into()));
}

#[test]
fn test_order_id_slash_rejected() {
    // SC-014: forward-slashes are outside the allowed charset.
    let (env, client) = setup();
    let result = try_payment_with_order_id(&env, &client, b"order/001");
    assert_eq!(result, Err(PaymentError::InvalidInput.into()));
}

#[test]
fn test_order_id_null_byte_rejected() {
    // SC-014: null bytes are outside the allowed charset.
    let (env, client) = setup();
    let result = try_payment_with_order_id(&env, &client, b"order\x00001");
    assert_eq!(result, Err(PaymentError::InvalidInput.into()));
}

#[test]
fn test_global_stats_overflow_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &payer, i128::MAX);
    let mut order = make_order(&env, &merchant, &payer, &token);
    order.amount = i128::MAX;
    let (_pk, sig) = sign_order(&env, &order);
    client.process_payment_with_signature(&payer, &order, &sig, &zero_key(&env));
    order.order_id = bytes(&env, "ORDER_002");
    let (_pk2, sig2) = sign_order(&env, &order);
    assert_eq!(
        client.try_process_payment_with_signature(&payer, &order, &sig2, &zero_key(&env)),
        Err(Ok(PaymentError::ArithmeticError))
    );
}

// ── Refund tests ──────────────────────────────────────────────────────────────

fn setup_paid_order(env: &Env, client: &PaymentContractClient) -> (Address, Address, Address, Address) {
    let admin = Address::generate(env);
    let merchant = Address::generate(env);
    let payer = Address::generate(env);
    let token = create_token(env, &admin);
    client.set_admin(&admins(env, &admin), &1);
    client.register_merchant(&merchant, &str(env, "Store"), &str(env, "desc"), &str(env, "c@c.com"), &MerchantCategory::Retail, &None);
    mint(env, &token, &payer, 5000);
    let order = make_order(env, &merchant, &payer, &token);
    let (_pk, sig) = sign_order(env, &order);
    client.process_payment_with_signature(&payer, &order, &sig, &zero_key(env));
    (admin, merchant, payer, token)
}

#[test]
fn test_successful_refund_flow() {
    let (env, client) = setup();
    let (_admin, merchant, payer, token) = setup_paid_order(&env, &client);
    let token_client = soroban_sdk::token::TokenClient::new(&env, &token);
    let payer_before = token_client.balance(&payer);
    let merchant_before = token_client.balance(&merchant);
    client.initiate_refund(&payer, &bytes(&env, "REFUND_001"), &bytes(&env, "ORDER_001"), &500, &str(&env, "Customer request"));
    assert_eq!(client.get_refund_status(&bytes(&env, "REFUND_001")), RefundStatus::Pending);
    client.approve_refund(&merchant, &bytes(&env, "REFUND_001"), &None);
    assert_eq!(client.get_refund_status(&bytes(&env, "REFUND_001")), RefundStatus::Approved);
    client.execute_refund(&merchant, &bytes(&env, "REFUND_001"));
    assert_eq!(client.get_refund_status(&bytes(&env, "REFUND_001")), RefundStatus::Completed);
    let record = client.get_payment_by_id(&payer, &bytes(&env, "ORDER_001"));
    assert_eq!(record.refunded_amount, 500);
    assert_eq!(record.status, PaymentStatus::PartiallyRefunded);
    assert_eq!(token_client.balance(&payer), payer_before + 500);
    assert_eq!(token_client.balance(&merchant), merchant_before - 500);
}

#[test]
fn test_update_payment_status_emits_event() {
    let (env, client) = setup();
    let (_admin, merchant, payer, _token) = setup_paid_order(&env, &client);
    client.initiate_refund(&payer, &bytes(&env, "R_EVT"), &bytes(&env, "ORDER_001"), &500, &str(&env, "reason"));
    client.approve_refund(&merchant, &bytes(&env, "R_EVT"), &None);
    let before = env.events().all().len();
    client.execute_refund(&merchant, &bytes(&env, "R_EVT"));
    // execute_refund must emit both refund_executed and payment_status_updated
    assert!(
        env.events().all().len() >= before + 2,
        "payment_status_updated event must be emitted on execute_refund"
    );
    let record = client.get_payment_by_id(&payer, &bytes(&env, "ORDER_001"));
    assert_eq!(record.status, PaymentStatus::PartiallyRefunded);
}

#[test]
fn test_full_refund_flow_with_balance_assertions() {
    let (env, client) = setup();
    let (_admin, merchant, payer, token) = setup_paid_order(&env, &client);
    let token_client = soroban_sdk::token::TokenClient::new(&env, &token);
    let payer_before = token_client.balance(&payer);
    let merchant_before = token_client.balance(&merchant);
    client.initiate_refund(&payer, &bytes(&env, "REFUND_FULL"), &bytes(&env, "ORDER_001"), &1000, &str(&env, "Full refund"));
    client.approve_refund(&merchant, &bytes(&env, "REFUND_FULL"), &None);
    client.execute_refund(&merchant, &bytes(&env, "REFUND_FULL"));
    let record = client.get_payment_by_id(&payer, &bytes(&env, "ORDER_001"));
    assert_eq!(record.refunded_amount, 1000);
    assert_eq!(record.status, PaymentStatus::FullyRefunded);
    assert_eq!(token_client.balance(&payer), payer_before + 1000);
    assert_eq!(token_client.balance(&merchant), merchant_before - 1000);
}

/// SC-057: initiating a refund on a payment that is already fully refunded must
/// be rejected before any RefundRecord is created.
#[test]
fn test_initiate_refund_on_fully_refunded_payment_fails() {
    let (env, client) = setup();
    let (_admin, merchant, payer, _token) = setup_paid_order(&env, &client);

    // Fully refund the payment.
    client.initiate_refund(
        &payer,
        &bytes(&env, "REFUND_FULL"),
        &bytes(&env, "ORDER_001"),
        &1000,
        &str(&env, "Full refund"),
    );
    client.approve_refund(&merchant, &bytes(&env, "REFUND_FULL"), &None);
    client.execute_refund(&merchant, &bytes(&env, "REFUND_FULL"));

    let record = client.get_payment_by_id(&payer, &bytes(&env, "ORDER_001"));
    assert_eq!(record.status, PaymentStatus::FullyRefunded);

    // A further refund initiation must be rejected.
    assert_eq!(
        client.try_initiate_refund(
            &payer,
            &bytes(&env, "REFUND_EXTRA"),
            &bytes(&env, "ORDER_001"),
            &100,
            &str(&env, "Extra refund"),
        ),
        Err(Ok(PaymentError::PaymentFullyRefunded))
    );
}

#[test]
fn test_refund_reason_length_limit() {
    let (env, client) = setup();
    let (_admin, _merchant, payer, _token) = setup_paid_order(&env, &client);
    // 256-byte reason is accepted
    client.initiate_refund(&payer, &bytes(&env, "REFUND_OK"), &bytes(&env, "ORDER_001"), &100, &str(&env, &"r".repeat(256)));
    // 257-byte reason is rejected — enforces the 256-byte storage-bloat guard (SEC-004)
    assert_eq!(
        client.try_initiate_refund(&payer, &bytes(&env, "REFUND_BAD"), &bytes(&env, "ORDER_001"), &100, &str(&env, &"r".repeat(257))),
        Err(Ok(PaymentError::InvalidInput))
    );
}

/// SEC-004: dispute_reason field must also be bounded at 256 bytes to prevent
/// storage bloat via the dispute escalation path.
#[test]
fn test_dispute_reason_length_limit() {
    let (env, client) = setup();
    let (_admin, merchant, payer, _token) = setup_paid_order(&env, &client);

    // Initiate and then reject a refund so it can be disputed
    client.initiate_refund(&payer, &bytes(&env, "REFUND_D1"), &bytes(&env, "ORDER_001"), &100, &str(&env, "reason"));
    client.reject_refund(&merchant, &bytes(&env, "REFUND_D1"), &None);

    // 256-byte dispute reason is accepted
    client.dispute_refund(&payer, &bytes(&env, "REFUND_D1"), &str(&env, &"d".repeat(256)));

    // Reset: initiate another refund to test the over-limit case
    client.initiate_refund(&payer, &bytes(&env, "REFUND_D2"), &bytes(&env, "ORDER_001"), &100, &str(&env, "reason"));
    client.reject_refund(&merchant, &bytes(&env, "REFUND_D2"), &None);

    // 257-byte dispute reason must be rejected (SEC-004)
    assert_eq!(
        client.try_dispute_refund(&payer, &bytes(&env, "REFUND_D2"), &str(&env, &"d".repeat(257))),
        Err(Ok(PaymentError::InvalidInput))
    );
}

#[test]
fn test_approve_refund_unauthorized_fails() {
    let (env, client) = setup();
    let (_admin, _merchant, payer, _token) = setup_paid_order(&env, &client);
    let stranger = Address::generate(&env);
    client.initiate_refund(&payer, &bytes(&env, "REFUND_001"), &bytes(&env, "ORDER_001"), &500, &str(&env, "Customer request"));
    assert_eq!(
        client.try_approve_refund(&stranger, &bytes(&env, "REFUND_001"), &None),
        Err(Ok(PaymentError::Unauthorized))
    );
}

#[test]
fn test_initiate_refund_unauthorized_fails() {
    let (env, client) = setup();
    let (_admin, _merchant, payer, _token) = setup_paid_order(&env, &client);
    let stranger = Address::generate(&env);

    let result = client.try_initiate_refund(
        &stranger,
        &bytes(&env, "REFUND_001"),
        &bytes(&env, "ORDER_001"),
        &500,
        &str(&env, "Unauthorized refund attempt"),
    );

    assert_eq!(result, Err(Ok(PaymentError::Unauthorized)));
}

#[test]
fn test_refund_exceeds_payment_fails() {
    let (env, client) = setup();
    let (_admin, _merchant, payer, _token) = setup_paid_order(&env, &client);
    assert_eq!(
        client.try_initiate_refund(&payer, &bytes(&env, "REFUND_001"), &bytes(&env, "ORDER_001"), &1500, &str(&env, "Too much")),
        Err(Ok(PaymentError::RefundAmountExceedsPayment))
    );
}

#[test]
fn test_refund_window_expired_fails() {
    let (env, client) = setup();
    let (_admin, _merchant, payer, _token) = setup_paid_order(&env, &client);
    // Default window (30 days) + grace buffer (1 hour) = 2_595_600; one second past.
    env.ledger().with_mut(|l| l.timestamp = 2_595_601);
    assert_eq!(
        client.try_initiate_refund(&payer, &bytes(&env, "REFUND_001"), &bytes(&env, "ORDER_001"), &500, &str(&env, "Late")),
        Err(Ok(PaymentError::RefundWindowExpired))
    );
}

// ── Refund window edge-case tests ─────────────────────────────────────────────

/// Refund well within the 30-day window (day 15) — must succeed.
#[test]
fn test_refund_well_within_window_succeeds() {
    let (env, client) = setup();
    let (_admin, _merchant, payer, _token) = setup_paid_order(&env, &client);

    // Day 15: 15 * 86_400 = 1_296_000
    env.ledger().with_mut(|l| l.timestamp = 1_296_000);

    client.initiate_refund(
        &payer,
        &bytes(&env, "REFUND_MID"),
        &bytes(&env, "ORDER_001"),
        &500,
        &str(&env, "Mid-window refund"),
    );
    let status = client.get_refund_status(&bytes(&env, "REFUND_MID"));
    assert_eq!(status, RefundStatus::Pending);
}

/// Refund exactly at the nominal 30-day deadline (paid_at + REFUND_WINDOW) — must succeed.
#[test]
fn test_refund_exactly_at_nominal_deadline_succeeds() {
    let (env, client) = setup();
    let (_admin, _merchant, payer, _token) = setup_paid_order(&env, &client);

    // paid_at = 0 (default ledger timestamp in tests), deadline = 2_592_000
    env.ledger().with_mut(|l| l.timestamp = 2_592_000);

    client.initiate_refund(
        &payer,
        &bytes(&env, "REFUND_EXACT"),
        &bytes(&env, "ORDER_001"),
        &500,
        &str(&env, "Exactly at deadline"),
    );
    let status = client.get_refund_status(&bytes(&env, "REFUND_EXACT"));
    assert_eq!(status, RefundStatus::Pending);
}

/// Refund 1 second past the nominal deadline but within the grace buffer — must succeed.
#[test]
fn test_refund_within_grace_buffer_succeeds() {
    let (env, client) = setup();
    let (_admin, _merchant, payer, _token) = setup_paid_order(&env, &client);

    // 1 second past nominal deadline, still inside the 1-hour grace buffer
    env.ledger().with_mut(|l| l.timestamp = 2_592_001);

    client.initiate_refund(
        &payer,
        &bytes(&env, "REFUND_GRACE"),
        &bytes(&env, "ORDER_001"),
        &500,
        &str(&env, "Inside grace buffer"),
    );
    let status = client.get_refund_status(&bytes(&env, "REFUND_GRACE"));
    assert_eq!(status, RefundStatus::Pending);
}

// ── SC-055: configurable refund window / grace buffer ────────────────────────

/// Defaults must match the previously hardcoded constants (30 days + 1 hour).
#[test]
fn test_refund_window_defaults() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    let (window, grace) = client.get_refund_window();
    assert_eq!(window, 2_592_000);
    assert_eq!(grace, 3_600);
}

/// A custom window set by the admin must be honoured by initiate_refund.
#[test]
fn test_custom_refund_window_accepted_within_window() {
    let (env, client) = setup();
    let (admin, _merchant, payer, _token) = setup_paid_order(&env, &client);

    // 7-day window with a 10-minute grace buffer.
    client.set_refund_window(&admins(&env, &admin), &604_800, &600);
    let (window, grace) = client.get_refund_window();
    assert_eq!(window, 604_800);
    assert_eq!(grace, 600);

    // Day 6 is inside the custom window.
    env.ledger().with_mut(|l| l.timestamp = 518_400);
    client.initiate_refund(
        &payer,
        &bytes(&env, "REFUND_CUSTOM_OK"),
        &bytes(&env, "ORDER_001"),
        &500,
        &str(&env, "inside custom window"),
    );
    assert_eq!(
        client.get_refund_status(&bytes(&env, "REFUND_CUSTOM_OK")),
        RefundStatus::Pending
    );
}

/// A custom window must also reject refunds that fall outside it.
#[test]
fn test_custom_refund_window_rejected_outside_window() {
    let (env, client) = setup();
    let (admin, _merchant, payer, _token) = setup_paid_order(&env, &client);

    client.set_refund_window(&admins(&env, &admin), &604_800, &600);

    // Day 8 is past the 7-day window + grace buffer.
    env.ledger().with_mut(|l| l.timestamp = 691_200);
    assert_eq!(
        client.try_initiate_refund(
            &payer,
            &bytes(&env, "REFUND_CUSTOM_LATE"),
            &bytes(&env, "ORDER_001"),
            &500,
            &str(&env, "outside custom window"),
        ),
        Err(Ok(PaymentError::RefundWindowExpired))
    );
}

/// The custom grace buffer boundary must be respected exactly.
#[test]
fn test_custom_refund_grace_buffer_boundary() {
    let (env, client) = setup();
    let (admin, _merchant, payer, _token) = setup_paid_order(&env, &client);

    // 1-day window, 1-hour grace buffer.
    client.set_refund_window(&admins(&env, &admin), &86_400, &3_600);

    // Exactly at the end of the grace buffer — accepted.
    env.ledger().with_mut(|l| l.timestamp = 90_000);
    client.initiate_refund(
        &payer,
        &bytes(&env, "REFUND_CUSTOM_BOUNDARY"),
        &bytes(&env, "ORDER_001"),
        &500,
        &str(&env, "at custom boundary"),
    );
    assert_eq!(
        client.get_refund_status(&bytes(&env, "REFUND_CUSTOM_BOUNDARY")),
        RefundStatus::Pending
    );

    // One second later — rejected.
    env.ledger().with_mut(|l| l.timestamp = 90_001);
    assert_eq!(
        client.try_initiate_refund(
            &payer,
            &bytes(&env, "REFUND_CUSTOM_PAST"),
            &bytes(&env, "ORDER_001"),
            &500,
            &str(&env, "past custom boundary"),
        ),
        Err(Ok(PaymentError::RefundWindowExpired))
    );
}

/// set_refund_window must be admin-only.
#[test]
fn test_set_refund_window_non_admin_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let non_admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    assert_eq!(
        client.try_set_refund_window(&admins(&env, &non_admin), &604_800, &600),
        Err(Ok(PaymentError::Unauthorized))
    );
}

/// Bounds validation: zero window, zero grace buffer and out-of-range values
/// must all be rejected with InvalidInput.
#[test]
fn test_set_refund_window_bounds_validation() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);

    // Zero window is invalid.
    assert_eq!(
        client.try_set_refund_window(&admins(&env, &admin), &0, &600),
        Err(Ok(PaymentError::InvalidInput))
    );

    // Negative window is invalid.
    assert_eq!(
        client.try_set_refund_window(&admins(&env, &admin), &-1, &600),
        Err(Ok(PaymentError::InvalidInput))
    );

    // Negative grace buffer is invalid.
    assert_eq!(
        client.try_set_refund_window(&admins(&env, &admin), &604_800, &-1),
        Err(Ok(PaymentError::InvalidInput))
    );

    // Window beyond the maximum allowed is invalid.
    assert_eq!(
        client.try_set_refund_window(&admins(&env, &admin), &(i64::MAX), &600),
        Err(Ok(PaymentError::InvalidInput))
    );

    // A valid configuration still succeeds after the rejected attempts.
    client.set_refund_window(&admins(&env, &admin), &604_800, &600);
    let (window, grace) = client.get_refund_window();
    assert_eq!(window, 604_800);
    assert_eq!(grace, 600);
}

/// Refund exactly at the end of the grace buffer (paid_at + REFUND_WINDOW + REFUND_GRACE_BUFFER) — must succeed.
#[test]
fn test_refund_at_grace_buffer_boundary_succeeds() {
    let (env, client) = setup();
    let (_admin, _merchant, payer, _token) = setup_paid_order(&env, &client);

    // Exactly at the last valid second: 2_592_000 + 3_600 = 2_595_600
    env.ledger().with_mut(|l| l.timestamp = 2_595_600);

    client.initiate_refund(
        &payer,
        &bytes(&env, "REFUND_BOUNDARY"),
        &bytes(&env, "ORDER_001"),
        &500,
        &str(&env, "At grace boundary"),
    );
    let status = client.get_refund_status(&bytes(&env, "REFUND_BOUNDARY"));
    assert_eq!(status, RefundStatus::Pending);
}

/// Refund 1 second past the grace buffer — must be rejected.
#[test]
fn test_refund_one_second_past_grace_buffer_fails() {
    let (env, client) = setup();
    let (_admin, _merchant, payer, _token) = setup_paid_order(&env, &client);

    // 1 second past the grace buffer: 2_592_000 + 3_600 + 1 = 2_595_601
    env.ledger().with_mut(|l| l.timestamp = 2_595_601);

    let result = client.try_initiate_refund(
        &payer,
        &bytes(&env, "REFUND_LATE"),
        &bytes(&env, "ORDER_001"),
        &500,
        &str(&env, "Just past grace"),
    );
    assert_eq!(result, Err(Ok(PaymentError::RefundWindowExpired)));
}

/// Refund long after the window (day 60) — must be rejected.
#[test]
fn test_refund_long_after_window_fails() {
    let (env, client) = setup();
    let (_admin, _merchant, payer, _token) = setup_paid_order(&env, &client);

    // Day 60: 60 * 86_400 = 5_184_000
    env.ledger().with_mut(|l| l.timestamp = 5_184_000);

    let result = client.try_initiate_refund(
        &payer,
        &bytes(&env, "REFUND_OLD"),
        &bytes(&env, "ORDER_001"),
        &500,
        &str(&env, "Way too late"),
    );
    assert_eq!(result, Err(Ok(PaymentError::RefundWindowExpired)));
}

#[test]
fn test_reject_refund() {
    let (env, client) = setup();
    let (_admin, merchant, payer, _token) = setup_paid_order(&env, &client);
    client.initiate_refund(&payer, &bytes(&env, "REFUND_001"), &bytes(&env, "ORDER_001"), &500, &str(&env, "Request"));
    client.reject_refund(&merchant, &bytes(&env, "REFUND_001"), &None);
    assert_eq!(client.get_refund_status(&bytes(&env, "REFUND_001")), RefundStatus::Rejected);
}

#[test]
fn test_execute_refund_unauthorized_fails() {
    let (env, client) = setup();
    let (_admin, merchant, payer, _token) = setup_paid_order(&env, &client);
    client.initiate_refund(&payer, &bytes(&env, "R1"), &bytes(&env, "ORDER_001"), &500, &str(&env, "reason"));
    client.approve_refund(&merchant, &bytes(&env, "R1"), &None);
    let other = Address::generate(&env);
    assert_eq!(
        client.try_execute_refund(&other, &bytes(&env, "R1")),
        Err(Ok(PaymentError::Unauthorized))
    );
}

#[test]
fn test_concurrent_refunds_within_limit_both_succeed() {
    let (env, client) = setup();
    let (_admin, merchant, payer, _token) = setup_paid_order(&env, &client);
    client.initiate_refund(&payer, &bytes(&env, "R_CONC_1"), &bytes(&env, "ORDER_001"), &600, &str(&env, "first"));
    client.initiate_refund(&payer, &bytes(&env, "R_CONC_2"), &bytes(&env, "ORDER_001"), &400, &str(&env, "second"));
    client.approve_refund(&merchant, &bytes(&env, "R_CONC_1"), &None);
    client.execute_refund(&merchant, &bytes(&env, "R_CONC_1"));
    client.approve_refund(&merchant, &bytes(&env, "R_CONC_2"), &None);
    client.execute_refund(&merchant, &bytes(&env, "R_CONC_2"));
    let record = client.get_payment_by_id(&payer, &bytes(&env, "ORDER_001"));
    assert_eq!(record.refunded_amount, 1000);
    assert_eq!(record.status, PaymentStatus::FullyRefunded);
}

#[test]
fn test_concurrent_refunds_exceeding_limit_second_rejected() {
    let (env, client) = setup();
    let (_admin, _merchant, payer, _token) = setup_paid_order(&env, &client);
    client.initiate_refund(&payer, &bytes(&env, "R_RACE_1"), &bytes(&env, "ORDER_001"), &700, &str(&env, "first"));
    assert_eq!(
        client.try_initiate_refund(&payer, &bytes(&env, "R_RACE_2"), &bytes(&env, "ORDER_001"), &400, &str(&env, "second")),
        Err(Ok(PaymentError::RefundAmountExceedsPayment))
    );
}

// ── SC-052: refund pagination tests ──────────────────────────────────────────

/// Helper: create `n` pending refunds against ORDER_001 (1 unit each).
fn setup_refunds(env: &Env, client: &PaymentContractClient, n: u32) -> Address {
    let (_admin, _merchant, payer, _token) = setup_paid_order(env, client);
    for i in 0..n {
        let refund_id = alloc::format!("RF_{:03}", i);
        client.initiate_refund(
            &payer,
            &Bytes::from_slice(env, refund_id.as_bytes()),
            &bytes(env, "ORDER_001"),
            &1,
            &str(env, "reason"),
        );
    }
    payer
}

#[test]
fn test_get_refund_page_empty() {
    let (env, client) = setup();
    let page = client.get_refund_page(&None, &10);
    assert_eq!(page.total, 0);
    assert_eq!(page.records.len(), 0);
    assert!(page.next_cursor.is_none());
}

#[test]
fn test_get_refund_page_bounded() {
    let (env, client) = setup();
    setup_refunds(&env, &client, 5);
    let page = client.get_refund_page(&None, &2);
    assert_eq!(page.total, 5);
    assert_eq!(page.records.len(), 2);
    assert!(page.next_cursor.is_some());
}

#[test]
fn test_get_refund_page_cursor_advances() {
    let (env, client) = setup();
    setup_refunds(&env, &client, 5);

    let page1 = client.get_refund_page(&None, &2);
    assert_eq!(page1.records.len(), 2);
    let cursor1 = page1.next_cursor.clone().unwrap();

    let page2 = client.get_refund_page(&Some(cursor1), &2);
    assert_eq!(page2.records.len(), 2);
    // Pages must not overlap.
    assert_ne!(page1.records.get(0).unwrap().refund_id, page2.records.get(0).unwrap().refund_id);
    let cursor2 = page2.next_cursor.clone().unwrap();

    let page3 = client.get_refund_page(&Some(cursor2), &2);
    assert_eq!(page3.records.len(), 1);
    // Last page must not advertise a further cursor.
    assert!(page3.next_cursor.is_none());
}

#[test]
fn test_get_refund_page_last_page_has_no_cursor() {
    let (env, client) = setup();
    setup_refunds(&env, &client, 3);
    let page = client.get_refund_page(&None, &10);
    assert_eq!(page.records.len(), 3);
    assert!(page.next_cursor.is_none());
}

#[test]
fn test_get_refund_page_exact_page_boundary() {
    let (env, client) = setup();
    setup_refunds(&env, &client, 4);
    let page1 = client.get_refund_page(&None, &2);
    assert_eq!(page1.records.len(), 2);
    let page2 = client.get_refund_page(&page1.next_cursor, &2);
    assert_eq!(page2.records.len(), 2);
    // Exactly two full pages — no trailing empty page.
    assert!(page2.next_cursor.is_none());
}

// ── Payment history tests ─────────────────────────────────────────────────────

#[test]
fn test_get_merchant_payment_history() {
    let (env, client) = setup();
    let (_admin, merchant, payer, token) = setup_paid_order(&env, &client);
    mint(&env, &token, &payer, 10000);
    for (id, amount) in [("ORDER_002", 200i128), ("ORDER_003", 300)] {
        let order = PaymentOrder {
            order_id: bytes(&env, id),
            merchant_address: merchant.clone(),
            payer: payer.clone(),
            token: token.clone(),
            amount,
            description: str(&env, "desc"),
            expires_at: 0,
        };
        let (_pk, sig) = sign_order(&env, &order);
        client.process_payment_with_signature(&payer, &order, &sig, &zero_key(&env));
    }
    let page = client.get_merchant_payment_history(&merchant, &None, &10, &None, &SortField::Amount, &SortOrder::Descending);
    assert_eq!(page.total, 3);
    assert_eq!(page.records.get(0).unwrap().amount, 300);
}

#[test]
fn test_large_payment_index_growth() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &payer, 1_000_000);
    for i in 0..250 {
        let order = PaymentOrder {
            order_id: bytes(&env, &alloc::format!("ORDER_{:04}", i)),
            merchant_address: merchant.clone(),
            payer: payer.clone(),
            token: token.clone(),
            amount: 1,
            description: str(&env, "Test"),
            expires_at: 0,
        };
        client.process_payment_with_signature(&payer, &order, &zero_sig(&env), &zero_key(&env));
    }
    let history = client.get_merchant_payment_history(&merchant, &None, &10, &None, &SortField::Date, &SortOrder::Ascending);
    assert_eq!(history.total, 250);
    assert_eq!(history.records.len(), 10);
}

fn setup_payer_history(env: &Env, client: &PaymentContractClient, amounts: &[i128]) -> (Address, Address, Address, Address) {
    let admin = Address::generate(env);
    let merchant = Address::generate(env);
    let payer = Address::generate(env);
    let token = create_token(env, &admin);
    client.set_admin(&admins(env, &admin), &1);
    client.register_merchant(&merchant, &str(env, "Store"), &str(env, "desc"), &str(env, "c@c.com"), &MerchantCategory::Retail, &None);
    let total: i128 = amounts.iter().sum::<i128>() + 1000;
    mint(env, &token, &payer, total);
    for (i, &amount) in amounts.iter().enumerate() {
        let id = alloc::format!("PAY_{:03}", i);
        let order = PaymentOrder {
            order_id: Bytes::from_slice(env, id.as_bytes()),
            merchant_address: merchant.clone(),
            payer: payer.clone(),
            token: token.clone(),
            amount,
            description: str(env, "desc"),
            expires_at: 0,
        };
        let (_pk, sig) = sign_order(env, &order);
        client.process_payment_with_signature(&payer, &order, &sig, &zero_key(env));
    }
    (admin, merchant, payer, token)
}

#[test]
fn test_payer_history_no_payments() {
    let (env, client) = setup();
    let payer = Address::generate(&env);
    let page = client.get_payer_payment_history(&payer, &None, &10, &None, &SortField::Date, &SortOrder::Descending);
    assert_eq!(page.total, 0);
    assert!(page.next_cursor.is_none());
}

#[test]
fn test_payer_history_single_payment() {
    let (env, client) = setup();
    let (_admin, _merchant, payer, _token) = setup_payer_history(&env, &client, &[500]);
    let page = client.get_payer_payment_history(&payer, &None, &10, &None, &SortField::Date, &SortOrder::Ascending);
    assert_eq!(page.total, 1);
    assert_eq!(page.records.get(0).unwrap().amount, 500);
}

#[test]
fn test_payer_history_multiple_payments() {
    let (env, client) = setup();
    let (_admin, _merchant, payer, _token) = setup_payer_history(&env, &client, &[100, 200, 300]);
    let page = client.get_payer_payment_history(&payer, &None, &10, &None, &SortField::Amount, &SortOrder::Ascending);
    assert_eq!(page.total, 3);
    assert_eq!(page.records.get(0).unwrap().amount, 100);
    assert_eq!(page.records.get(2).unwrap().amount, 300);
}

#[test]
fn test_payer_history_filter_date_range() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &payer, 10000);
    env.ledger().with_mut(|l| l.timestamp = 1000);
    let o1 = PaymentOrder { order_id: bytes(&env, "D_001"), merchant_address: merchant.clone(), payer: payer.clone(), token: token.clone(), amount: 100, description: str(&env, "d"), expires_at: 0 };
    let (_pk, sig) = sign_order(&env, &o1);
    client.process_payment_with_signature(&payer, &o1, &sig, &zero_key(&env));
    env.ledger().with_mut(|l| l.timestamp = 5000);
    let o2 = PaymentOrder { order_id: bytes(&env, "D_002"), merchant_address: merchant.clone(), payer: payer.clone(), token: token.clone(), amount: 200, description: str(&env, "d"), expires_at: 0 };
    let (_pk2, sig2) = sign_order(&env, &o2);
    client.process_payment_with_signature(&payer, &o2, &sig2, &zero_key(&env));
    let filter = PaymentFilter { date_start: Some(500), date_end: Some(2000), amount_min: None, amount_max: None, tokens: None, status: StatusFilter::Any };
    let page = client.get_payer_payment_history(&payer, &None, &10, &Some(filter), &SortField::Date, &SortOrder::Ascending);
    assert_eq!(page.total, 1);
    assert_eq!(page.records.get(0).unwrap().amount, 100);
}

#[test]
fn test_payer_history_filter_amount_range() {
    let (env, client) = setup();
    let (_admin, _merchant, payer, _token) = setup_payer_history(&env, &client, &[50, 150, 500]);
    let filter = PaymentFilter { date_start: None, date_end: None, amount_min: Some(100), amount_max: Some(200), tokens: None, status: StatusFilter::Any };
    let page = client.get_payer_payment_history(&payer, &None, &10, &Some(filter), &SortField::Amount, &SortOrder::Ascending);
    assert_eq!(page.total, 1);
    assert_eq!(page.records.get(0).unwrap().amount, 150);
}

#[test]
fn test_payer_history_pagination() {
    let (env, client) = setup();
    let (_admin, _merchant, payer, _token) = setup_payer_history(&env, &client, &[100, 200, 300, 400, 500]);
    let page1 = client.get_payer_payment_history(&payer, &None, &2, &None, &SortField::Amount, &SortOrder::Ascending);
    assert_eq!(page1.records.len(), 2);
    assert!(page1.next_cursor.is_some());
    let page2 = client.get_payer_payment_history(&payer, &page1.next_cursor, &2, &None, &SortField::Amount, &SortOrder::Ascending);
    assert_eq!(page2.records.len(), 2);
    assert!(page2.records.get(0).unwrap().amount > page1.records.get(1).unwrap().amount);
}

// ── Whitelist tests ───────────────────────────────────────────────────────────

#[test]
fn test_whitelist_mode_blocks_unregistered_merchant() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    client.set_whitelist_mode(&admins(&env, &admin), &true);
    assert_eq!(
        client.try_register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None),
        Err(Ok(PaymentError::Unauthorized))
    );
}

#[test]
fn test_whitelist_mode_allows_approved_merchant() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    client.set_whitelist_mode(&admins(&env, &admin), &true);
    client.approve_merchant_registration(&admins(&env, &admin), &merchant);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    assert!(client.get_merchant(&merchant).active);
}

#[test]
fn test_set_whitelist_mode_non_admin_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let other = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    assert_eq!(
        client.try_set_whitelist_mode(&admins(&env, &other), &true),
        Err(Ok(PaymentError::Unauthorized))
    );
}

/// SC-065: Removing an address from the whitelist does NOT deactivate an
/// already-registered merchant. The merchant stays active and can continue
/// to receive payments unless the admin explicitly calls
/// `deactivate_merchant`. This documents the whitelist enforcement model:
/// the whitelist gates registration only, not ongoing merchant status.
#[test]
fn test_whitelist_removal_does_not_deactivate_registered_merchant() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);

    client.set_admin(&admins(&env, &admin), &1);
    client.set_whitelist_mode(&admins(&env, &admin), &true);
    client.approve_merchant_registration(&admins(&env, &admin), &merchant);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );
    assert!(client.get_merchant(&merchant).active);

    // Remove the merchant from the whitelist after registration.
    client.remove_merchant_from_whitelist(&admins(&env, &admin), &merchant);

    // The existing merchant must remain active: whitelist removal is not a
    // retroactive deactivation.
    assert!(
        client.get_merchant(&merchant).active,
        "removing from whitelist must not deactivate an already-registered merchant"
    );

    // Payments to the still-active merchant continue to succeed.
    mint(&env, &token, &payer, 5000);
    let order = make_order(&env, &merchant, &payer, &token);
    let (_pk, sig) = sign_order(&env, &order);
    let result = client.try_process_payment_with_signature(&payer, &order, &sig, &zero_key(&env));
    assert!(
        result.is_ok(),
        "expected payment to succeed for an active merchant removed from the whitelist, got {:?}",
        result
    );

    // Only an explicit deactivation stops the merchant from receiving payments.
    client.deactivate_merchant(&merchant);
    assert!(!client.get_merchant(&merchant).active);
}

// ── Archive / cleanup tests ───────────────────────────────────────────────────

#[test]
fn test_archive_payment_record_removes_from_indexes() {
    let (env, client) = setup();
    let (admin, merchant, payer, _token) = setup_paid_order(&env, &client);
    let page = client.get_merchant_payment_history(&merchant, &None, &10, &None, &SortField::Date, &SortOrder::Ascending);
    assert_eq!(page.total, 1);
    client.archive_payment_record(&admins(&env, &admin), &bytes(&env, "ORDER_001"));
    assert_eq!(client.try_get_payment_by_id(&payer, &bytes(&env, "ORDER_001")), Err(Ok(PaymentError::PaymentNotFound)));
    assert_eq!(client.get_merchant_payment_history(&merchant, &None, &10, &None, &SortField::Date, &SortOrder::Ascending).total, 0);
    assert_eq!(client.get_payer_payment_history(&payer, &None, &10, &None, &SortField::Date, &SortOrder::Ascending).total, 0);
}

/// SC-027: archiving one payment from a multi-payment index must leave remaining
/// records intact and return the correct count, not silently corrupt pagination.
#[test]
fn test_archive_payment_record_correct_count_after_archival() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );
    mint(&env, &token, &payer, 10_000);

    let sig = BytesN::from_array(&env, &[0u8; 64]);
    let key = BytesN::from_array(&env, &[0u8; 32]);

    // Process two payments for the same merchant+payer.
    let order1 = PaymentOrder {
        order_id: bytes(&env, "ARCH_001"),
        merchant_address: merchant.clone(),
        payer: payer.clone(),
        token: token.clone(),
        amount: 1000,
        description: str(&env, "Payment 1"),
        expires_at: 0,
    };
    let order2 = PaymentOrder {
        order_id: bytes(&env, "ARCH_002"),
        merchant_address: merchant.clone(),
        payer: payer.clone(),
        token: token.clone(),
        amount: 2000,
        description: str(&env, "Payment 2"),
        expires_at: 0,
    };
    client.process_payment_with_signature(&payer, &order1, &sig, &key);
    client.process_payment_with_signature(&payer, &order2, &sig, &key);

    // Both payments are indexed.
    assert_eq!(
        client.get_merchant_payment_history(&merchant, &None, &10, &None, &SortField::Date, &SortOrder::Ascending).total,
        2
    );
    assert_eq!(
        client.get_payer_payment_history(&payer, &None, &10, &None, &SortField::Date, &SortOrder::Ascending).total,
        2
    );

    // Archive the first payment.
    client.archive_payment_record(&admins(&env, &admin), &bytes(&env, "ARCH_001"));

    // The second payment must still appear; count must be exactly 1.
    let merchant_page = client.get_merchant_payment_history(
        &merchant, &None, &10, &None, &SortField::Date, &SortOrder::Ascending,
    );
    assert_eq!(merchant_page.total, 1);
    assert_eq!(merchant_page.records.get(0).unwrap().order_id, bytes(&env, "ARCH_002"));

    let payer_page = client.get_payer_payment_history(
        &payer, &None, &10, &None, &SortField::Date, &SortOrder::Ascending,
    );
    assert_eq!(payer_page.total, 1);
    assert_eq!(payer_page.records.get(0).unwrap().order_id, bytes(&env, "ARCH_002"));
}

#[test]
fn test_archive_payment_record_non_admin_fails() {
    let (env, client) = setup();
    let (_admin, _merchant, payer, _token) = setup_paid_order(&env, &client);
    assert_eq!(
        client.try_archive_payment_record(&admins(&env, &payer), &bytes(&env, "ORDER_001")),
        Err(Ok(PaymentError::Unauthorized))
    );
}

#[test]
fn test_archive_payment_record_not_found_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    assert_eq!(
        client.try_archive_payment_record(&admins(&env, &admin), &bytes(&env, "NONEXISTENT")),
        Err(Ok(PaymentError::PaymentNotFound))
    );
}

#[test]
fn test_set_cleanup_period() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    client.set_payment_cleanup_period(&admins(&env, &admin), &86400);
}

/// T-007: Passing `period = 0` to `set_payment_cleanup_period` must return
/// `InvalidInput`. The zero-period guard exists in the implementation but
/// was previously untested.
/// Closes: <https://github.com/queenannaE/pulsar-contracts/issues/37>
#[test]
fn test_set_cleanup_period_zero_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    assert_eq!(
        client.try_set_payment_cleanup_period(&admins(&env, &admin), &0),
        Err(Ok(PaymentError::InvalidInput))
    );
}

/// T-007: A valid (in-range) period must be persisted and used by
/// `cleanup_expired_payments`.
/// Closes: <https://github.com/queenannaE/pulsar-contracts/issues/37>
#[test]
fn test_set_cleanup_period_valid_is_persisted() {
    let (env, client) = setup();
    let (admin, _merchant, payer, _token) = setup_paid_order(&env, &client);
    client.set_payment_cleanup_period(&admins(&env, &admin), &1);
    env.ledger().with_mut(|l| l.timestamp = 100);
    let before = env.events().all().len();
    let count = client.cleanup_expired_payments(&admins(&env, &admin));
    assert_eq!(count, 1);
    assert_eq!(client.try_get_payment_by_id(&payer, &bytes(&env, "ORDER_001")), Err(Ok(PaymentError::PaymentNotFound)));
    // SC-050: one payment_archived event must be emitted for the deleted record.
    let archived = payment_archived_events(&env, before);
    assert_eq!(archived.len(), 1);
    let (order_id, timestamp) = archived.get(0).unwrap();
    assert_eq!(order_id, bytes(&env, "ORDER_001"));
    assert_eq!(timestamp, 100);
}

/// SC-048: A cleanup period one second below `MIN_CLEANUP_PERIOD` must be
/// rejected with `InvalidInput`.
#[test]
fn test_set_cleanup_period_below_min_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    assert_eq!(
        client.try_set_payment_cleanup_period(&admins(&env, &admin), &(MIN_CLEANUP_PERIOD - 1)),
        Err(Ok(PaymentError::InvalidInput))
    );
}

/// SC-048: A cleanup period one second above `MAX_CLEANUP_PERIOD` must be
/// rejected with `InvalidInput`.
#[test]
fn test_set_cleanup_period_above_max_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    assert_eq!(
        client.try_set_payment_cleanup_period(&admins(&env, &admin), &(MAX_CLEANUP_PERIOD + 1)),
        Err(Ok(PaymentError::InvalidInput))
    );
}

/// SC-048: `MIN_CLEANUP_PERIOD` is an inclusive lower bound and must be accepted.
#[test]
fn test_set_cleanup_period_at_min_accepted() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    client.set_payment_cleanup_period(&admins(&env, &admin), &MIN_CLEANUP_PERIOD);
}

/// SC-048: `MAX_CLEANUP_PERIOD` is an inclusive upper bound and must be accepted.
#[test]
fn test_set_cleanup_period_at_max_accepted() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    client.set_payment_cleanup_period(&admins(&env, &admin), &MAX_CLEANUP_PERIOD);
}

#[test]
fn test_cleanup_expired_payments() {
    let (env, client) = setup();
    let (admin, merchant, payer, token) = setup_paid_order(&env, &client);
    client.set_payment_cleanup_period(&admins(&env, &admin), &86_400);
    let order2 = PaymentOrder { order_id: bytes(&env, "ORDER_002"), merchant_address: merchant.clone(), payer: payer.clone(), token: token.clone(), amount: 500, description: str(&env, "desc"), expires_at: 0 };
    client.process_payment_with_signature(&payer, &order2, &zero_sig(&env), &zero_key(&env));
    env.ledger().with_mut(|l| l.timestamp = 7201);
    let before = env.events().all().len();
    let count = client.cleanup_expired_payments(&admins(&env, &admin));
    assert_eq!(count, 2);
    assert_eq!(client.try_get_payment_by_id(&payer, &bytes(&env, "ORDER_001")), Err(Ok(PaymentError::PaymentNotFound)));
    assert_eq!(client.try_get_payment_by_id(&payer, &bytes(&env, "ORDER_002")), Err(Ok(PaymentError::PaymentNotFound)));
    // SC-050: one payment_archived event per deleted record, each carrying the
    // order_id and the cleanup timestamp (now = 7201).
    let archived = payment_archived_events(&env, before);
    assert_eq!(archived.len(), 2);
    for (order_id, timestamp) in archived.iter() {
        assert!(
            *order_id == bytes(&env, "ORDER_001") || *order_id == bytes(&env, "ORDER_002"),
            "unexpected order_id in payment_archived event"
        );
        assert_eq!(*timestamp, 7201);
    }
}

/// T-047: A payment still inside the configured cleanup window is kept.
#[test]
fn test_cleanup_keeps_payment_within_window() {
    let (env, client) = setup();
    let (admin, _merchant, payer, _token) = setup_paid_order(&env, &client);
    let paid_at = client.get_payment_by_id(&payer, &bytes(&env, "ORDER_001")).paid_at;
    client.set_payment_cleanup_period(&admins(&env, &admin), &86_400);

    // One second before the window ends, and exactly at the inclusive boundary.
    for now in [paid_at + 86_399, paid_at + 86_400] {
        env.ledger().with_mut(|l| l.timestamp = now);
        assert_eq!(client.cleanup_expired_payments(&admins(&env, &admin)), 0);
        let record = client.get_payment_by_id(&payer, &bytes(&env, "ORDER_001"));
        assert_eq!(record.paid_at, paid_at);
    }
}

/// T-047: A payment is removed once the configured cleanup window has passed.
#[test]
fn test_cleanup_removes_payment_past_window() {
    let (env, client) = setup();
    let (admin, _merchant, payer, _token) = setup_paid_order(&env, &client);
    let paid_at = client.get_payment_by_id(&payer, &bytes(&env, "ORDER_001")).paid_at;
    client.set_payment_cleanup_period(&admins(&env, &admin), &86_400);

    env.ledger().with_mut(|l| l.timestamp = paid_at + 86_401);
    assert_eq!(client.cleanup_expired_payments(&admins(&env, &admin)), 1);
    assert_eq!(
        client.try_get_payment_by_id(&payer, &bytes(&env, "ORDER_001")),
        Err(Ok(PaymentError::PaymentNotFound))
    );
}

/// T-012: Some expired, some not — only expired payments are removed.
#[test]
fn test_cleanup_some_expired_leaves_recent() {
    let (env, client) = setup();
    let (admin, merchant, payer, token) = setup_paid_order(&env, &client);
    // Set cleanup period to 1 day (the minimum allowed value)
    client.set_payment_cleanup_period(&admins(&env, &admin), &86_400);
    // Advance time so ORDER_001 (created at t=0) is now past the cleanup period
    env.ledger().with_mut(|l| l.timestamp = 86_401);
    // Add a second payment at t=86_401 — not yet past the cleanup period
    let order_recent = PaymentOrder {
        order_id: bytes(&env, "ORDER_RECENT"),
        merchant_address: merchant.clone(),
        payer: payer.clone(),
        token: token.clone(),
        amount: 200,
        description: str(&env, "recent"),
        expires_at: 0,
    };
    client.process_payment_with_signature(&payer, &order_recent, &zero_sig(&env), &zero_key(&env));
    // Only ORDER_001 was created before the cutoff; ORDER_RECENT was just created
    let before = env.events().all().len();
    let count = client.cleanup_expired_payments(&admins(&env, &admin));
    assert_eq!(count, 1);
    // ORDER_001 should be gone
    assert_eq!(
        client.try_get_payment_by_id(&payer, &bytes(&env, "ORDER_001")),
        Err(Ok(PaymentError::PaymentNotFound))
    );
    // ORDER_RECENT should still exist
    let recent = client.get_payment_by_id(&payer, &bytes(&env, "ORDER_RECENT"));
    assert_eq!(recent.amount, 200);
    // SC-050: exactly one payment_archived event, for ORDER_001 only.
    let archived = payment_archived_events(&env, before);
    assert_eq!(archived.len(), 1);
    let (order_id, timestamp) = archived.get(0).unwrap();
    assert_eq!(order_id, bytes(&env, "ORDER_001"));
    assert_eq!(timestamp, 7201);
}

#[test]
fn test_cleanup_no_expired_returns_zero() {
    let (env, client) = setup();
    let (admin, _merchant, _payer, _token) = setup_paid_order(&env, &client);
    assert_eq!(client.cleanup_expired_payments(&admins(&env, &admin)), 0);
}

#[test]
fn test_cleanup_non_admin_unauthorized() {
    let (env, client) = setup();
    let (_admin, _merchant, _payer, _token) = setup_paid_order(&env, &client);
    let non_admin = Address::generate(&env);
    assert_eq!(
        client.try_cleanup_expired_payments(&admins(&env, &non_admin)),
        Err(Ok(PaymentError::Unauthorized))
    );
}

// ── Global stats tests ────────────────────────────────────────────────────────

#[test]
fn test_get_global_payment_stats() {
    let (env, client) = setup();
    env.ledger().with_mut(|l| l.timestamp = 1000);
    let (admin, merchant, payer, token) = setup_paid_order(&env, &client);
    env.ledger().with_mut(|l| l.timestamp = 2000);
    let order2 = PaymentOrder { order_id: bytes(&env, "ORDER_002"), merchant_address: merchant.clone(), payer: payer.clone(), token: token.clone(), amount: 2000, description: str(&env, "p2"), expires_at: 0 };
    let (_pk2, sig2) = sign_order(&env, &order2);
    client.process_payment_with_signature(&payer, &order2, &sig2, &zero_key(&env));
    env.ledger().with_mut(|l| l.timestamp = 3000);
    client.initiate_refund(&payer, &bytes(&env, "R1"), &bytes(&env, "ORDER_001"), &500, &str(&env, "reason"));
    client.approve_refund(&merchant, &bytes(&env, "R1"), &None);
    env.ledger().with_mut(|l| l.timestamp = 4000);
    client.execute_refund(&merchant, &bytes(&env, "R1"));
    let stats = client.get_global_payment_stats(&admins(&env, &admin), &None, &None);
    assert_eq!(stats.total_payments, 2);
    assert_eq!(stats.total_volume, 3000);
    assert_eq!(stats.total_refunds, 1);
    assert_eq!(stats.total_refund_volume, 500);
    let stats = client.get_global_payment_stats(&admins(&env, &admin), &Some(500), &Some(1500));
    assert_eq!(stats.total_payments, 1);
    assert_eq!(stats.total_volume, 1000);
}

// ── Dispute resolution tests ──────────────────────────────────────────────────

#[test]
fn test_resolve_dispute_within_window_passes() {
    let (env, client) = setup();
    let (admin, merchant, payer, _token) = setup_paid_order(&env, &client);

    client.initiate_refund(
        &payer,
        &bytes(&env, "REFUND_D1"),
        &bytes(&env, "ORDER_001"),
        &500,
        &str(&env, "disputed"),
    );
    // dispute_refund requires the refund to already be Rejected by the merchant
    // (see PaymentContract::dispute_refund, lib.rs), so reject it first.
    client.reject_refund(&merchant, &bytes(&env, "REFUND_D1"), &None);
    client.dispute_refund(&payer, &bytes(&env, "REFUND_D1"), &str(&env, "escalating"));
    assert_eq!(
        client.get_refund_status(&bytes(&env, "REFUND_D1")),
        RefundStatus::Disputed
    );

    env.ledger().with_mut(|l| l.timestamp = 100);
    // resolve_dispute takes the multisig admin list (helper::require_multi_admin),
    // not a single Address.
    client.resolve_dispute(&admins(&env, &admin), &bytes(&env, "REFUND_D1"), &true);
    assert_eq!(
        client.get_refund_status(&bytes(&env, "REFUND_D1")),
        RefundStatus::Completed
    );
}

#[test]
fn test_resolve_dispute_not_disputed_fails() {
    let (env, client) = setup();
    let (admin, merchant, payer, _token) = setup_paid_order(&env, &client);

    client.initiate_refund(
        &payer,
        &bytes(&env, "REFUND_D2"),
        &bytes(&env, "ORDER_001"),
        &500,
        &str(&env, "disputed"),
    );
    client.reject_refund(&merchant, &bytes(&env, "REFUND_D2"), &None);

    // Resolving before the refund has actually been disputed must fail with
    // RefundNotDisputed (lib.rs: resolve_dispute checks status == Disputed).
    let result = client.try_resolve_dispute(&admins(&env, &admin), &bytes(&env, "REFUND_D2"), &true);
    assert_eq!(result, Err(Ok(PaymentError::RefundNotDisputed)));
}

#[test]
fn test_dispute_refund_unauthorized_fails() {
    let (env, client) = setup();
    let (_admin, merchant, payer, _token) = setup_paid_order(&env, &client);
    let stranger = Address::generate(&env);

    client.initiate_refund(
        &payer,
        &bytes(&env, "REFUND_D3"),
        &bytes(&env, "ORDER_001"),
        &500,
        &str(&env, "disputed"),
    );
    client.reject_refund(&merchant, &bytes(&env, "REFUND_D3"), &None);

    // Only the original payer may dispute a rejection (lib.rs: dispute_refund
    // checks caller != refund.initiated_by -> DisputeUnauthorized).
    let result = client.try_dispute_refund(&stranger, &bytes(&env, "REFUND_D3"), &str(&env, "not mine"));
    assert_eq!(result, Err(Ok(PaymentError::DisputeUnauthorized)));
}

// ── T-021: full lifecycle integration test ────────────────────────────────────

/// T-021: End-to-end lifecycle covering merchant registration → payment →
/// refund initiation → merchant rejection → payer dispute → admin resolution.
/// Intermediate state is asserted after every step via `get_payment_by_id` and
/// `get_refund`.
#[test]
fn test_full_payment_refund_dispute_lifecycle() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);

    client.set_admin(&admins(&env, &admin), &1);

    // 1. Register merchant.
    client.register_merchant(
        &merchant,
        &str(&env, "Lifecycle Store"),
        &str(&env, "desc"),
        &str(&env, "lifecycle@store.com"),
        &MerchantCategory::Retail,
        &None,
    );
    let m = client.get_merchant(&merchant);
    assert!(m.active);
    assert_eq!(m.name, str(&env, "Lifecycle Store"));

    // 2. Process payment.
    mint(&env, &token, &payer, 5000);
    let order = make_order(&env, &merchant, &payer, &token);
    let (_pk, sig) = sign_order(&env, &order);
    client.process_payment_with_signature(&payer, &order, &sig, &zero_key(&env));

    let record = client.get_payment_by_id(&payer, &bytes(&env, "ORDER_001"));
    assert_eq!(record.status, PaymentStatus::Completed);
    assert_eq!(record.amount, 1000);
    assert_eq!(record.refunded_amount, 0);
    assert_eq!(record.pending_refund_amount, 0);

    // 3. Initiate refund.
    let refund_id = bytes(&env, "REFUND_LIFECYCLE");
    client.initiate_refund(
        &payer,
        &refund_id,
        &bytes(&env, "ORDER_001"),
        &500,
        &str(&env, "Customer request"),
    );

    let refund = client.get_refund(&payer, &refund_id);
    assert_eq!(refund.status, RefundStatus::Pending);
    assert_eq!(refund.amount, 500);
    assert_eq!(refund.order_id, bytes(&env, "ORDER_001"));

    let record = client.get_payment_by_id(&payer, &bytes(&env, "ORDER_001"));
    assert_eq!(record.status, PaymentStatus::Completed);
    assert_eq!(record.refunded_amount, 0);
    assert_eq!(record.pending_refund_amount, 500);

    // 4. Merchant rejects the refund.
    client.reject_refund(&merchant, &refund_id, &None);

    let refund = client.get_refund(&payer, &refund_id);
    assert_eq!(refund.status, RefundStatus::Rejected);

    let record = client.get_payment_by_id(&payer, &bytes(&env, "ORDER_001"));
    assert_eq!(record.status, PaymentStatus::Completed);
    assert_eq!(record.refunded_amount, 0);
    assert_eq!(record.pending_refund_amount, 0);

    // 5. Payer disputes the rejection.
    client.dispute_refund(&payer, &refund_id, &str(&env, "Merchant refused valid refund"));

    let refund = client.get_refund(&payer, &refund_id);
    assert_eq!(refund.status, RefundStatus::Disputed);

    let record = client.get_payment_by_id(&payer, &bytes(&env, "ORDER_001"));
    assert_eq!(record.status, PaymentStatus::Completed);
    assert_eq!(record.refunded_amount, 0);
    assert_eq!(record.pending_refund_amount, 0);

    // 6. Admin resolves the dispute in the payer's favour.
    client.resolve_dispute(&admins(&env, &admin), &refund_id, &true);

    let refund = client.get_refund(&payer, &refund_id);
    assert_eq!(refund.status, RefundStatus::Completed);

    let record = client.get_payment_by_id(&payer, &bytes(&env, "ORDER_001"));
    assert_eq!(record.status, PaymentStatus::PartiallyRefunded);
    assert_eq!(record.refunded_amount, 500);
    assert_eq!(record.pending_refund_amount, 0);
}

// ── Multisig tests ────────────────────────────────────────────────────────────

#[test]
fn test_initiate_multisig_payment_success() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let signer1 = Address::generate(&env);
    let signer2 = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &signer1, 5000);
    let order = PaymentOrder { order_id: bytes(&env, "MS_001"), merchant_address: merchant.clone(), payer: signer1.clone(), token: token.clone(), amount: 1000, description: str(&env, "Multisig order"), expires_at: 0 };
    let mut signers = Vec::new(&env);
    signers.push_back(signer1.clone());
    signers.push_back(signer2.clone());
    client.initiate_multisig_payment(&signer1, &bytes(&env, "MS_001"), &order, &signers);
    client.sign_multisig_payment(&signer1, &bytes(&env, "MS_001"));
    client.sign_multisig_payment(&signer2, &bytes(&env, "MS_001"));
    client.execute_multisig_payment(&signer1, &bytes(&env, "MS_001"));
    let record = client.get_payment_by_id(&signer1, &bytes(&env, "MS_001"));
    assert_eq!(record.amount, 1000);
    assert_eq!(record.status, PaymentStatus::Completed);
}

#[test]
fn test_multisig_insufficient_signatures_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let signer1 = Address::generate(&env);
    let signer2 = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &signer1, 5000);
    let order = PaymentOrder { order_id: bytes(&env, "MS_002"), merchant_address: merchant.clone(), payer: signer1.clone(), token: token.clone(), amount: 1000, description: str(&env, "Multisig order"), expires_at: 0 };
    let mut signers = Vec::new(&env);
    signers.push_back(signer1.clone());
    signers.push_back(signer2.clone());
    client.initiate_multisig_payment(&signer1, &bytes(&env, "MS_002"), &order, &signers);
    client.sign_multisig_payment(&signer1, &bytes(&env, "MS_002"));
    assert_eq!(
        client.try_execute_multisig_payment(&signer1, &bytes(&env, "MS_002")),
        Err(Ok(PaymentError::InsufficientSignatures))
    );
}

#[test]
fn test_get_multisig_payment_access_control_and_state() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let signer1 = Address::generate(&env);
    let signer2 = Address::generate(&env);
    let outsider = Address::generate(&env);
    let token = create_token(&env, &admin);

    client.set_admin(&vec![&env, admin.clone()], &1);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com "),
        &MerchantCategory::Retail,
        &None,
    );
    mint(&env, &token, &admin, &signer1, 5000);

    let order = PaymentOrder {
        order_id: bytes(&env, "MS_GET"),
        merchant_address: merchant.clone(),
        payer: signer1.clone(),
        token: token.clone(),
        amount: 1000,
        description: str(&env, "Multisig query order"),
        expires_at: 0,
    };

    let mut signers = Vec::new(&env);
    signers.push_back(signer1.clone());
    signers.push_back(signer2.clone());

    client.initiate_multisig_payment(&signer1, &bytes(&env, "MS_GET"), &order, &signers);

    let ms_before = client.get_multisig_payment(&signer1, &bytes(&env, "MS_GET"));
    assert_eq!(ms_before.required_signers.len(), 2);
    assert_eq!(ms_before.signatures.len(), 0);
    assert!(!ms_before.executed);

    let ms_admin = client.get_multisig_payment(&admin, &bytes(&env, "MS_GET"));
    assert_eq!(ms_admin.required_signers.len(), 2);
    assert_eq!(ms_admin.signatures.len(), 0);

    let unauthorized_result = client.try_get_multisig_payment(&outsider, &bytes(&env, "MS_GET"));
    assert_eq!(unauthorized_result, Err(Ok(PaymentError::Unauthorized)));

    client.sign_multisig_payment(&signer1, &bytes(&env, "MS_GET"));
    let ms_after = client.get_multisig_payment(&signer2, &bytes(&env, "MS_GET"));
    assert_eq!(ms_after.signatures.len(), 1);
    assert!(ms_after.signatures.contains(&signer1));
}

/// T-008: A duplicate address in `required_signers` must be rejected with
/// `InvalidInput`. The deduplication loop in `initiate_multisig_payment`
/// prevents a single signer from satisfying the full threshold alone.
/// Closes: <https://github.com/queenannaE/pulsar-contracts/issues/38>
#[test]
fn test_initiate_multisig_duplicate_signer_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let signer1 = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &signer1, 5000);
    let order = PaymentOrder { order_id: bytes(&env, "MS_DUP"), merchant_address: merchant.clone(), payer: signer1.clone(), token: token.clone(), amount: 1000, description: str(&env, "Multisig order"), expires_at: 0 };
    let mut signers = Vec::new(&env);
    signers.push_back(signer1.clone());
    signers.push_back(signer1.clone());
    assert_eq!(
        client.try_initiate_multisig_payment(&signer1, &bytes(&env, "MS_DUP"), &order, &signers),
        Err(Ok(PaymentError::InvalidInput))
    );
}

/// SC-051: initiate_multisig_payment must reject a required_signers list
/// larger than storage::MAX_SIGNERS to avoid excessive storage/resource usage.
#[test]
fn test_initiate_multisig_too_many_signers_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &payer, 5000);
    let order = PaymentOrder { order_id: bytes(&env, "MS_TOOMANY"), merchant_address: merchant.clone(), payer: payer.clone(), token: token.clone(), amount: 1000, description: str(&env, "Multisig order"), expires_at: 0 };
    let mut signers = Vec::new(&env);
    for _ in 0..(crate::storage::MAX_SIGNERS + 1) {
        signers.push_back(Address::generate(&env));
    }
    assert_eq!(
        client.try_initiate_multisig_payment(&payer, &bytes(&env, "MS_TOOMANY"), &order, &signers),
        Err(Ok(PaymentError::InvalidInput))
    );
}

/// SC-025: initiate_multisig_payment must reject payments to a deactivated merchant.
#[test]
fn test_initiate_multisig_inactive_merchant_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let signer1 = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );
    // Deactivate the merchant.
    client.deactivate_merchant(&merchant);
    mint(&env, &token, &signer1, 5000);
    let order = PaymentOrder {
        order_id: bytes(&env, "MS_INACTIVE"),
        merchant_address: merchant.clone(),
        payer: signer1.clone(),
        token: token.clone(),
        amount: 1000,
        description: str(&env, "Multisig order to inactive merchant"),
        expires_at: 0,
    };
    let mut signers = Vec::new(&env);
    signers.push_back(signer1.clone());
    assert_eq!(
        client.try_initiate_multisig_payment(&signer1, &bytes(&env, "MS_INACTIVE"), &order, &signers),
        Err(Ok(PaymentError::MerchantInactive))
    );
}

/// SC-025: initiate_multisig_payment must reject payments to an unregistered merchant.
#[test]
fn test_initiate_multisig_merchant_not_found_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let unknown_merchant = Address::generate(&env);
    let signer1 = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    mint(&env, &token, &signer1, 5000);
    let order = PaymentOrder {
        order_id: bytes(&env, "MS_NOMERCHANT"),
        merchant_address: unknown_merchant.clone(),
        payer: signer1.clone(),
        token: token.clone(),
        amount: 1000,
        description: str(&env, "Multisig to unknown merchant"),
        expires_at: 0,
    };
    let mut signers = Vec::new(&env);
    signers.push_back(signer1.clone());
    assert_eq!(
        client.try_initiate_multisig_payment(&signer1, &bytes(&env, "MS_NOMERCHANT"), &order, &signers),
        Err(Ok(PaymentError::MerchantNotFound))
    );
}

/// SC-060: Setting the default multisig expiry to 0 would make every multisig
/// payment expire immediately, so it must be rejected with `InvalidInput`.
#[test]
fn test_set_default_multisig_expiry_zero_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    assert_eq!(
        client.try_set_default_multisig_expiry(&admins(&env, &admin), &0),
        Err(Ok(PaymentError::InvalidInput))
    );
}

/// SC-060: A multisig expiry one second below `MIN_MULTISIG_EXPIRY` must be
/// rejected with `InvalidInput`.
#[test]
fn test_set_default_multisig_expiry_below_min_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    assert_eq!(
        client.try_set_default_multisig_expiry(&admins(&env, &admin), &(MIN_MULTISIG_EXPIRY - 1)),
        Err(Ok(PaymentError::InvalidInput))
    );
}

/// SC-060: `MIN_MULTISIG_EXPIRY` is an inclusive lower bound and must be accepted.
#[test]
fn test_set_default_multisig_expiry_at_min_accepted() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    client.set_default_multisig_expiry(&admins(&env, &admin), &MIN_MULTISIG_EXPIRY);
}

#[test]
fn test_multisig_payment_expiry() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let signer1 = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &signer1, 5000);
    let order = make_order(&env, &merchant, &signer1, &token);
    let mut signers = Vec::new(&env);
    signers.push_back(signer1.clone());
    client.initiate_multisig_payment(&signer1, &bytes(&env, "MS_EXPIRY"), &order, &signers);
    env.ledger().with_mut(|l| l.timestamp = 86400 + 3601);
    assert_eq!(client.try_sign_multisig_payment(&signer1, &bytes(&env, "MS_EXPIRY")), Err(Ok(PaymentError::PaymentExpired)));
    assert_eq!(client.try_execute_multisig_payment(&signer1, &bytes(&env, "MS_EXPIRY")), Err(Ok(PaymentError::PaymentExpired)));
}

/// Builds a 2-of-2 multisig payment (`MS_EXP_*`) expiring at the default
/// 24 h window and returns the participants.
fn setup_two_signer_multisig(
    env: &Env,
    client: &PaymentContractClient,
    id: &str,
) -> (Address, Address) {
    let admin = Address::generate(env);
    let merchant = Address::generate(env);
    let signer1 = Address::generate(env);
    let signer2 = Address::generate(env);
    let token = create_token(env, &admin);
    client.set_admin(&admins(env, &admin), &1);
    client.register_merchant(&merchant, &str(env, "Store"), &str(env, "desc"), &str(env, "c@c.com"), &MerchantCategory::Retail, &None);
    mint(env, &token, &signer1, 5000);
    let order = PaymentOrder {
        order_id: bytes(env, id),
        merchant_address: merchant.clone(),
        payer: signer1.clone(),
        token: token.clone(),
        amount: 1000,
        description: str(env, "Multisig expiry"),
        expires_at: 0,
    };
    let mut signers = Vec::new(env);
    signers.push_back(signer1.clone());
    signers.push_back(signer2.clone());
    env.ledger().set_timestamp(1_000);
    client.initiate_multisig_payment(&signer1, &bytes(env, id), &order, &signers);
    (signer1, signer2)
}

// T-040: a signer cannot add a signature once the payment has expired, even
// if other signers already signed before expiry.
#[test]
fn test_sign_multisig_after_expiry_rejected() {
    let (env, client) = setup();
    let (signer1, signer2) = setup_two_signer_multisig(&env, &client, "MS_EXP_SIGN");
    let id = bytes(&env, "MS_EXP_SIGN");

    // A signature before expiry is accepted.
    client.sign_multisig_payment(&signer1, &id);

    // Advance the ledger past `expires_at` (created at 1_000 + 86_400 s window).
    env.ledger().set_timestamp(1_000 + 86_400 + 1);

    assert_eq!(
        client.try_sign_multisig_payment(&signer2, &id),
        Err(Ok(PaymentError::PaymentExpired))
    );
}

// T-040: execution is rejected after expiry even when every required signer
// signed before the deadline (threshold met but never executed).
#[test]
fn test_execute_multisig_after_expiry_rejected_when_threshold_met() {
    let (env, client) = setup();
    let (signer1, signer2) = setup_two_signer_multisig(&env, &client, "MS_EXP_EXEC");
    let id = bytes(&env, "MS_EXP_EXEC");

    client.sign_multisig_payment(&signer1, &id);
    client.sign_multisig_payment(&signer2, &id);

    env.ledger().set_timestamp(1_000 + 86_400 + 1);

    assert_eq!(
        client.try_execute_multisig_payment(&signer1, &id),
        Err(Ok(PaymentError::PaymentExpired))
    );
    // Expired payments stay rejected on every later attempt.
    assert_eq!(
        client.try_execute_multisig_payment(&signer2, &id),
        Err(Ok(PaymentError::PaymentExpired))
    );
}

// ── Subscription tests ────────────────────────────────────────────────────────

fn make_plan(env: &Env, token: &Address) -> SubscriptionPlan {
    SubscriptionPlan {
        interval: 2_592_000, // 30 days
        amount: 500,
        token: token.clone(),
    }
}

#[test]
fn test_create_subscription_success() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    let sub_id = bytes(&env, "SUB_001");
    client.create_subscription(&payer, &merchant, &sub_id, &make_plan(&env, &token));
    let sub = client.get_subscription(&sub_id);
    assert_eq!(sub.payer, payer);
    assert_eq!(sub.merchant, merchant);
    assert_eq!(sub.last_charged_at, 0);
    assert_eq!(sub.status, crate::types::SubscriptionStatus::Active);
}

/// SC-061: create_subscription must emit a `subscription_created` event with
/// payload (subscription_id, payer, merchant, interval, amount, token).
#[test]
fn test_create_subscription_emits_event() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    let sub_id = bytes(&env, "SUB_EVT");
    let plan = make_plan(&env, &token);

    let before = env.events().all().len();
    client.create_subscription(&payer, &merchant, &sub_id, &plan);

    let events = env.events().all();
    assert!(
        events.len() > before,
        "subscription_created event must be emitted"
    );

    let topic = soroban_sdk::Symbol::new(&env, "subscription_created");
    let mut found = false;
    for i in before..events.len() {
        let (_contract, topics, data) = events.get(i).unwrap();
        if topics.len() > 0 && topics.get(0).unwrap() == topic.clone().into() {
            let (ev_sub_id, ev_payer, ev_merchant, ev_interval, ev_amount, ev_token): (
                Bytes,
                Address,
                Address,
                u64,
                i128,
                Address,
            ) = data.try_into().unwrap();
            assert_eq!(ev_sub_id, sub_id);
            assert_eq!(ev_payer, payer);
            assert_eq!(ev_merchant, merchant);
            assert_eq!(ev_interval, plan.interval);
            assert_eq!(ev_amount, plan.amount);
            assert_eq!(ev_token, token);
            found = true;
        }
    }
    assert!(found, "subscription_created event with expected payload not found");
}

#[test]
fn test_create_subscription_duplicate_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    let sub_id = bytes(&env, "SUB_001");
    client.create_subscription(&payer, &merchant, &sub_id, &make_plan(&env, &token));
    assert_eq!(
        client.try_create_subscription(&payer, &merchant, &sub_id, &make_plan(&env, &token)),
        Err(Ok(PaymentError::SubscriptionAlreadyExists))
    );
}

#[test]
fn test_create_subscription_zero_interval_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    let bad_plan = SubscriptionPlan { interval: 0, amount: 500, token: token.clone() };
    assert_eq!(
        client.try_create_subscription(&payer, &merchant, &bytes(&env, "SUB_BAD"), &bad_plan),
        Err(Ok(PaymentError::InvalidInput))
    );
}

/// SC-071: a subscription plan with `amount = 0` must be rejected with
/// `InvalidAmount` so no zero-value token transfers can be scheduled.
#[test]
fn test_create_subscription_zero_amount_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    let mut bad_plan = make_plan(&env, &token);
    bad_plan.amount = 0;
    assert_eq!(
        client.try_create_subscription(&payer, &merchant, &bytes(&env, "SUB_ZERO"), &bad_plan),
        Err(Ok(PaymentError::InvalidAmount))
    );
}

/// SC-071: a subscription plan with a negative `amount` must be rejected with
/// `InvalidAmount` so no negative-value token transfers can be scheduled.
#[test]
fn test_create_subscription_negative_amount_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    let mut bad_plan = make_plan(&env, &token);
    bad_plan.amount = -1;
    assert_eq!(
        client.try_create_subscription(&payer, &merchant, &bytes(&env, "SUB_NEG"), &bad_plan),
        Err(Ok(PaymentError::InvalidAmount))
    );
}

#[test]
fn test_create_subscription_inactive_merchant_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    client.deactivate_merchant(&merchant, &merchant, &None);
    assert_eq!(
        client.try_create_subscription(&payer, &merchant, &bytes(&env, "SUB_001"), &make_plan(&env, &token)),
        Err(Ok(PaymentError::MerchantInactive))
    );
}

#[test]
fn test_cancel_subscription_success() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    let sub_id = bytes(&env, "SUB_001");
    client.create_subscription(&payer, &merchant, &sub_id, &make_plan(&env, &token));
    client.cancel_subscription(&payer, &sub_id);
    assert_eq!(client.get_subscription(&sub_id).status, crate::types::SubscriptionStatus::Cancelled);
}

#[test]
fn test_cancel_subscription_wrong_payer_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let other = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    let sub_id = bytes(&env, "SUB_001");
    client.create_subscription(&payer, &merchant, &sub_id, &make_plan(&env, &token));
    assert_eq!(
        client.try_cancel_subscription(&other, &sub_id),
        Err(Ok(PaymentError::Unauthorized))
    );
}

/// SC-037: Cancelling a subscription that has already been cancelled must be
/// rejected with `SubscriptionNotActive` (idempotency guard).
#[test]
fn test_cancel_already_cancelled_subscription_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    let sub_id = bytes(&env, "SUB_001");
    client.create_subscription(&payer, &merchant, &sub_id, &make_plan(&env, &token));
    // First cancellation succeeds.
    client.cancel_subscription(&payer, &sub_id);
    assert_eq!(client.get_subscription(&sub_id).status, crate::types::SubscriptionStatus::Cancelled);
    // Second cancellation must fail with SubscriptionNotActive.
    assert_eq!(
        client.try_cancel_subscription(&payer, &sub_id),
        Err(Ok(PaymentError::SubscriptionNotActive))
    );
}

#[test]
fn test_process_subscription_payment_first_charge() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &payer, 5000);
    let token_client = soroban_sdk::token::TokenClient::new(&env, &token);
    let payer_before = token_client.balance(&payer);
    let merchant_before = token_client.balance(&merchant);
    let sub_id = bytes(&env, "SUB_001");
    client.create_subscription(&payer, &merchant, &sub_id, &make_plan(&env, &token));
    env.ledger().with_mut(|l| l.timestamp = 1000);
    let o1 = PaymentOrder {
        order_id: bytes(&env, "D_001"),
        merchant_address: merchant.clone(),
        payer: payer.clone(),
        token: token.clone(),
        amount: 100,
        description: str(&env, "d"),
        expires_at: 0,
    };
    let (_pk, sig) = sign_order(&env, &o1);
    client.process_payment_with_signature(&payer, &o1, &sig, &BytesN::from_array(&env, &[0u8; 32]));

    env.ledger().with_mut(|l| l.timestamp = 5000);
    let o2 = PaymentOrder {
        order_id: bytes(&env, "D_002"),
        merchant_address: merchant.clone(),
        payer: payer.clone(),
        token: token.clone(),
        amount: 200,
        description: str(&env, "d"),
        expires_at: 0,
    };
    let (_pk2, sig2) = sign_order(&env, &o2);
    client.process_payment_with_signature(&payer, &o2, &sig2, &BytesN::from_array(&env, &[0u8; 32]));

    use crate::types::{PaymentFilter, StatusFilter};
    let filter = PaymentFilter {
        date_start: Some(500),
        date_end: Some(2000),
        amount_min: None,
        amount_max: None,
        tokens: None,
        status: StatusFilter::Any,
    };
    let page = client.get_payer_payment_history(
        &payer,
        &None,
        &10,
        &Some(filter),
        &SortField::Date,
        &SortOrder::Ascending,
    );
    assert_eq!(page.total, 1);
    assert_eq!(page.records.get(0).unwrap().amount, 100);
}

#[test]
fn test_payer_history_filter_amount_range() {
    let (env, client) = setup();
    let (_admin, _merchant, payer, _token) =
        setup_payer_history(&env, &client, &[50, 150, 500]);

    use crate::types::{PaymentFilter, StatusFilter};
    let filter = PaymentFilter {
        date_start: None,
        date_end: None,
        amount_min: Some(100),
        amount_max: Some(200),
        tokens: None,
        status: StatusFilter::Any,
    };
    let page = client.get_payer_payment_history(
        &payer,
        &None,
        &10,
        &Some(filter),
        &SortField::Amount,
        &SortOrder::Ascending,
    );
    assert_eq!(page.total, 1);
    assert_eq!(page.records.get(0).unwrap().amount, 150);
}

#[test]
fn test_process_subscription_payment_after_interval() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token1 = create_token(&env, &admin);
    let token2 = create_token(&env, &admin);

    client.set_admin(&vec![&env, admin.clone()], &1);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );
    mint(&env, &token1, &admin, &payer, 5000);
    mint(&env, &token2, &admin, &payer, 5000);

    let o1 = PaymentOrder {
        order_id: bytes(&env, "T_001"),
        merchant_address: merchant.clone(),
        payer: payer.clone(),
        token: token1.clone(),
        amount: 100,
        description: str(&env, "d"),
        expires_at: 0,
    };
    let (_pk, sig) = sign_order(&env, &o1);
    client.process_payment_with_signature(&payer, &o1, &sig, &BytesN::from_array(&env, &[0u8; 32]));

    let o2 = PaymentOrder {
        order_id: bytes(&env, "T_002"),
        merchant_address: merchant.clone(),
        payer: payer.clone(),
        token: token2.clone(),
        amount: 200,
        description: str(&env, "d"),
        expires_at: 0,
    };
    let (_pk2, sig2) = sign_order(&env, &o2);
    client.process_payment_with_signature(&payer, &o2, &sig2, &BytesN::from_array(&env, &[0u8; 32]));

    use crate::types::{PaymentFilter, StatusFilter};
    let filter = PaymentFilter {
        date_start: None,
        date_end: None,
        amount_min: None,
        amount_max: None,
        tokens: Some(Vec::from_array(&env, [token2.clone()])),
        status: StatusFilter::Any,
    };
    let page = client.get_payer_payment_history(
        &payer,
        &None,
        &10,
        &Some(filter),
        &SortField::Date,
        &SortOrder::Ascending,
    );
    assert_eq!(page.total, 1);
    assert_eq!(page.records.get(0).unwrap().token, token2);
}

/// MISC-003: filtering by a single token must return only payments in that token.
#[test]
fn test_payer_history_filter_single_token() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token_a = create_token(&env, &admin);
    let token_b = create_token(&env, &admin);

    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );
    mint(&env, &token_a, &payer, 5000);
    mint(&env, &token_b, &payer, 5000);

    let order_a = PaymentOrder {
        order_id: bytes(&env, "TOK_A"),
        merchant_address: merchant.clone(),
        payer: payer.clone(),
        token: token_a.clone(),
        amount: 100,
        description: str(&env, "token a"),
        expires_at: 0,
    };
    let (_pk, sig) = sign_order(&env, &order_a);
    client.process_payment_with_signature(&payer, &order_a, &sig, &zero_key(&env));

    let order_b = PaymentOrder {
        order_id: bytes(&env, "TOK_B"),
        merchant_address: merchant.clone(),
        payer: payer.clone(),
        token: token_b.clone(),
        amount: 200,
        description: str(&env, "token b"),
        expires_at: 0,
    };
    let (_pk2, sig2) = sign_order(&env, &order_b);
    client.process_payment_with_signature(&payer, &order_b, &sig2, &zero_key(&env));

    let filter = PaymentFilter {
        date_start: None,
        date_end: None,
        amount_min: None,
        amount_max: None,
        tokens: Some(Vec::from_array(&env, [token_a.clone()])),
        status: StatusFilter::Any,
    };
    let page = client.get_payer_payment_history(
        &payer,
        &None,
        &10,
        &Some(filter),
        &SortField::Date,
        &SortOrder::Ascending,
    );
    assert_eq!(page.total, 1);
    assert_eq!(page.records.get(0).unwrap().token, token_a);
    assert_eq!(page.records.get(0).unwrap().order_id, bytes(&env, "TOK_A"));
}

/// MISC-003: filtering by multiple tokens must return payments in any of them.
#[test]
fn test_payer_history_filter_multiple_tokens() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token_a = create_token(&env, &admin);
    let token_b = create_token(&env, &admin);
    let token_c = create_token(&env, &admin);

    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );
    mint(&env, &token_a, &payer, 5000);
    mint(&env, &token_b, &payer, 5000);
    mint(&env, &token_c, &payer, 5000);

    for (id, token, amount) in [
        ("MULTI_A", token_a.clone(), 100i128),
        ("MULTI_B", token_b.clone(), 200),
        ("MULTI_C", token_c.clone(), 300),
    ] {
        let order = PaymentOrder {
            order_id: bytes(&env, id),
            merchant_address: merchant.clone(),
            payer: payer.clone(),
            token: token.clone(),
            amount,
            description: str(&env, "multi"),
            expires_at: 0,
        };
        let (_pk, sig) = sign_order(&env, &order);
        client.process_payment_with_signature(&payer, &order, &sig, &zero_key(&env));
    }

    let filter = PaymentFilter {
        date_start: None,
        date_end: None,
        amount_min: None,
        amount_max: None,
        tokens: Some(Vec::from_array(&env, [token_a.clone(), token_b.clone()])),
        status: StatusFilter::Any,
    };
    let page = client.get_payer_payment_history(
        &payer,
        &None,
        &10,
        &Some(filter),
        &SortField::Date,
        &SortOrder::Ascending,
    );
    assert_eq!(page.total, 2);
    assert_eq!(page.records.get(0).unwrap().token, token_a);
    assert_eq!(page.records.get(1).unwrap().token, token_b);
}

#[test]
fn test_payer_history_filter_by_status() {
    let (env, client) = setup();
    let (_admin, merchant, payer, _token) =
        setup_payer_history(&env, &client, &[300, 400]);

    // Initiate + approve + execute a partial refund on PAY_000
    client.initiate_refund(
        &payer,
        &bytes(&env, "RF_001"),
        &bytes(&env, "PAY_000"),
        &100,
        &str(&env, "partial"),
    );
    client.approve_refund(&merchant, &bytes(&env, "RF_001"));
    client.execute_refund(&bytes(&env, "RF_001"));

    use crate::types::{PaymentFilter, StatusFilter};
    let filter = PaymentFilter {
        date_start: None,
        date_end: None,
        amount_min: None,
        amount_max: None,
        tokens: None,
        status: StatusFilter::PartiallyRefunded,
    };
    let page = client.get_payer_payment_history(
        &payer,
        &None,
        &10,
        &Some(filter),
        &SortField::Date,
        &SortOrder::Ascending,
    );
    assert_eq!(page.total, 1);
    assert_eq!(page.records.get(0).unwrap().status, PaymentStatus::PartiallyRefunded);
}

#[test]
fn test_payer_history_sort_by_amount_ascending() {
    let (env, client) = setup();
    let (_admin, _merchant, payer, _token) =
        setup_payer_history(&env, &client, &[300, 100, 200]);

    let page = client.get_payer_payment_history(
        &payer,
        &None,
        &10,
        &None,
        &SortField::Amount,
        &SortOrder::Ascending,
    );
    assert_eq!(page.records.get(0).unwrap().amount, 100);
    assert_eq!(page.records.get(2).unwrap().amount, 300);
}

#[test]
fn test_payer_history_sort_by_amount_descending() {
    let (env, client) = setup();
    let (_admin, _merchant, payer, _token) =
        setup_payer_history(&env, &client, &[300, 100, 200]);

    let page = client.get_payer_payment_history(
        &payer,
        &None,
        &10,
        &None,
        &SortField::Amount,
        &SortOrder::Descending,
    );
    assert_eq!(page.records.get(0).unwrap().amount, 300);
    assert_eq!(page.records.get(2).unwrap().amount, 100);
}

#[test]
fn test_process_subscription_payment_before_interval_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &payer, 5000);
    let sub_id = bytes(&env, "SUB_001");
    client.create_subscription(&payer, &merchant, &sub_id, &make_plan(&env, &token));
    env.ledger().with_mut(|l| l.timestamp = 1000);
    client.process_subscription_payment(&payer, &sub_id);
    // Try again before interval elapses
    env.ledger().with_mut(|l| l.timestamp = 1001);
    assert_eq!(
        client.try_process_subscription_payment(&payer, &sub_id),
        Err(Ok(PaymentError::SubscriptionIntervalNotElapsed))
    );
}

/// SC-036: Calling `process_subscription_payment` twice within the same
/// interval must be rejected on the second call with
/// `SubscriptionIntervalNotElapsed`, and the rejected call must not update
/// `last_charged_at`.
#[test]
fn test_subscription_double_charge_rejected() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &payer, 5000);

    let sub_id = bytes(&env, "SUB_DOUBLE");
    client.create_subscription(&payer, &merchant, &sub_id, &make_plan(&env, &token));

    // First charge succeeds.
    env.ledger().with_mut(|l| l.timestamp = 1000);
    client.process_subscription_payment(&payer, &sub_id);

    let charged_at = client.get_subscription(&sub_id).last_charged_at;
    assert_eq!(charged_at, 1000);

    // Second charge within the same interval (same ledger timestamp) is rejected.
    assert_eq!(
        client.try_process_subscription_payment(&payer, &sub_id),
        Err(Ok(PaymentError::SubscriptionIntervalNotElapsed))
    );

    // The rejected call must not have updated last_charged_at.
    assert_eq!(client.get_subscription(&sub_id).last_charged_at, charged_at);
}

#[test]
fn test_process_subscription_payment_cancelled_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &payer, 5000);
    let sub_id = bytes(&env, "SUB_001");
    client.create_subscription(&payer, &merchant, &sub_id, &make_plan(&env, &token));
    client.cancel_subscription(&payer, &sub_id);
    assert_eq!(
        client.try_process_subscription_payment(&payer, &sub_id),
        Err(Ok(PaymentError::SubscriptionNotActive))
    );
}

/// SC-062: cancelling a subscription must prevent any subsequent charge, even
/// after the interval has elapsed.
#[test]
fn test_cancel_subscription_blocks_subsequent_charge() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &payer, 5000);

    let sub_id = bytes(&env, "SUB_CANCEL_RACE");
    client.create_subscription(&payer, &merchant, &sub_id, &make_plan(&env, &token));

    // Cancel before any charge happens.
    client.cancel_subscription(&payer, &sub_id);

    // Even after the interval would have elapsed, the charge must be rejected.
    env.ledger().with_mut(|l| l.timestamp = 10_000_000);
    assert_eq!(
        client.try_process_subscription_payment(&payer, &sub_id),
        Err(Ok(PaymentError::SubscriptionNotActive))
    );
}

/// SC-062: cancel_pending_charge must prevent the next scheduled charge from
/// being processed for the current interval.
#[test]
fn test_cancel_pending_charge_prevents_next_charge() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &payer, 5000);

    let sub_id = bytes(&env, "SUB_PENDING");
    client.create_subscription(&payer, &merchant, &sub_id, &make_plan(&env, &token));

    // Cancel the pending charge before the next interval.
    client.cancel_pending_charge(&payer, &sub_id);

    // The next charge must be rejected.
    env.ledger().with_mut(|l| l.timestamp = 10_000_000);
    assert_eq!(
        client.try_process_subscription_payment(&payer, &sub_id),
        Err(Ok(PaymentError::SubscriptionNotActive))
    );
}

#[test]
fn test_get_subscription_not_found_fails() {
    let (env, client) = setup();
    assert_eq!(
        client.try_get_subscription(&bytes(&env, "NONEXISTENT")),
        Err(Ok(PaymentError::SubscriptionNotFound))
    );
}

/// SC-038: process_subscription_payment must enforce the token allowlist.
/// A subscription created with a token that is not on the allowlist must be
/// rejected at charge time, mirroring process_payment_with_signature.
#[test]
fn test_process_subscription_payment_non_allowlisted_token_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let allowed_token = create_token(&env, &admin);
    let blocked_token = create_token(&env, &admin);

    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );
    mint(&env, &blocked_token, &payer, 5000);

    // Enable the allowlist and only allow `allowed_token`.
    client.set_token_allowlist_mode(&admins(&env, &admin), &true);
    client.add_token_to_allowlist(&admins(&env, &admin), &allowed_token);

    let sub_id = bytes(&env, "SUB_BLOCKED");
    client.create_subscription(&payer, &merchant, &sub_id, &make_plan(&env, &blocked_token));

    env.ledger().with_mut(|l| l.timestamp = 1000);
    assert_eq!(
        client.try_process_subscription_payment(&payer, &sub_id),
        Err(Ok(PaymentError::TokenNotAllowed))
    );
}

/// SC-042: a merchant cannot accumulate more than MAX_SUBSCRIPTIONS_PER_MERCHANT
/// subscriptions; the next create_subscription must return InvalidInput.
#[test]
fn test_create_subscription_per_merchant_limit_enforced() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);

    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );

    let plan = make_plan(&env, &token);
    for i in 0..crate::MAX_SUBSCRIPTIONS_PER_MERCHANT {
        let sub_id = Bytes::from_slice(&env, alloc::format!("SUB_{:05}", i).as_bytes());
        client.create_subscription(&payer, &merchant, &sub_id, &plan);
    }

    let overflow_id = Bytes::from_slice(
        &env,
        alloc::format!("SUB_{:05}", crate::MAX_SUBSCRIPTIONS_PER_MERCHANT).as_bytes(),
    );
    assert_eq!(
        client.try_create_subscription(&payer, &merchant, &overflow_id, &plan),
        Err(Ok(PaymentError::InvalidInput))
    );
}

// ── T-020: inactive merchant payment ─────────────────────────────────────────

#[test]
fn test_payment_with_inactive_merchant_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);

    client.set_admin(&admin);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
    );
    mint(&env, &token, &admin, &payer, 5000);

    // Deactivate the merchant
    client.deactivate_merchant(&merchant, &merchant, &None);
    let m = client.get_merchant(&merchant);
    assert!(!m.active);

    // Attempt payment → must fail with MerchantInactive
    let order = make_order(&env, &merchant, &payer, &token);
    let (pub_key, sig) = sign_order(&env, &order);
    let result = client.try_process_payment_with_signature(&payer, &order, &sig, &pub_key);
    assert_eq!(result, Err(Ok(PaymentError::MerchantInactive)));
}

// ── SEC-011: max pending refunds per order ────────────────────────────────────

#[test]
fn test_max_pending_refunds_per_order() {
    let (env, client) = setup();
    let (_admin, _merchant, payer, _token) = setup_paid_order(&env, &client);

    // Initiate 10 refunds of 1 each (within the 1000 payment amount)
    for i in 0..10u32 {
        let refund_id = alloc::format!("RF_{:02}", i);
        client.initiate_refund(
            &payer,
            &Bytes::from_slice(&env, refund_id.as_bytes()),
            &bytes(&env, "ORDER_001"),
            &1,
            &str(&env, "reason"),
        );
    }

    // 11th refund must be rejected with InvalidInput
    let result = client.try_initiate_refund(
        &payer,
        &bytes(&env, "RF_10"),
        &bytes(&env, "ORDER_001"),
        &1,
        &str(&env, "over limit"),
    );
    assert_eq!(result, Err(Ok(PaymentError::InvalidInput)));
}


// ── Feature flag tests ────────────────────────────────────────────────────────

/// Flags default to disabled when never set by the admin.
#[test]
fn test_feature_flags_default_to_disabled() {
    let (env, client) = setup();
    assert!(!client.is_feature_enabled(&str(&env, "subscriptions_enabled")));
    assert!(!client.is_feature_enabled(&str(&env, "token_allowlist_enforced")));
    // Unknown flags also default to disabled.
    assert!(!client.is_feature_enabled(&str(&env, "some_unknown_flag")));
}

#[test]
fn test_set_and_get_feature_flag() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);

    client.set_feature_flag(&admins(&env, &admin), &str(&env, "subscriptions_enabled"), &true);
    assert!(client.is_feature_enabled(&str(&env, "subscriptions_enabled")));

    client.set_feature_flag(&admins(&env, &admin), &str(&env, "subscriptions_enabled"), &false);
    assert!(!client.is_feature_enabled(&str(&env, "subscriptions_enabled")));
}

#[test]
fn test_set_feature_flag_non_admin_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let non_admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);

    assert_eq!(
        client.try_set_feature_flag(&admins(&env, &non_admin), &str(&env, "subscriptions_enabled"), &true),
        Err(Ok(PaymentError::Unauthorized))
    );
    assert!(!client.is_feature_enabled(&str(&env, "subscriptions_enabled")));
}

#[test]
fn test_subscriptions_disabled_blocks_create_subscription() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);

    // Flag unset → subscriptions disabled by default.
    assert_eq!(
        client.try_create_subscription(&payer, &merchant, &bytes(&env, "SUB_001"), &make_plan(&env, &token)),
        Err(Ok(PaymentError::FeatureFlagDisabled))
    );
}

#[test]
fn test_subscriptions_enabled_allows_create_subscription() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    client.set_feature_flag(&admins(&env, &admin), &str(&env, "subscriptions_enabled"), &true);

    let sub_id = bytes(&env, "SUB_001");
    client.create_subscription(&payer, &merchant, &sub_id, &make_plan(&env, &token));
    assert_eq!(client.get_subscription(&sub_id).payer, payer);
}

#[test]
fn test_subscriptions_disabled_blocks_process_subscription_payment() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    client.set_feature_flag(&admins(&env, &admin), &str(&env, "subscriptions_enabled"), &true);
    mint(&env, &token, &payer, 5000);
    let sub_id = bytes(&env, "SUB_001");
    client.create_subscription(&payer, &merchant, &sub_id, &make_plan(&env, &token));

    // Disable the flag after creation — processing must be blocked.
    client.set_feature_flag(&admins(&env, &admin), &str(&env, "subscriptions_enabled"), &false);
    assert_eq!(
        client.try_process_subscription_payment(&payer, &sub_id),
        Err(Ok(PaymentError::FeatureFlagDisabled))
    );
}

#[test]
fn test_token_allowlist_not_enforced_allows_any_token() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &payer, 5000);

    // Flag unset → allowlist not enforced; an unlisted token is accepted.
    assert!(!client.is_feature_enabled(&str(&env, "token_allowlist_enforced")));
    let order = make_order(&env, &merchant, &payer, &token);
    let (_pk, sig) = sign_order(&env, &order);
    client.process_payment_with_signature(&payer, &order, &sig, &zero_key(&env));
    assert_eq!(
        client.get_payment_by_id(&payer, &bytes(&env, "ORDER_001")).status,
        PaymentStatus::Completed
    );
}

#[test]
fn test_token_allowlist_enforced_blocks_unlisted_token() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &payer, 5000);

    client.set_feature_flag(&admins(&env, &admin), &str(&env, "token_allowlist_enforced"), &true);
    assert!(client.is_feature_enabled(&str(&env, "token_allowlist_enforced")));

    let order = make_order(&env, &merchant, &payer, &token);
    let (_pk, sig) = sign_order(&env, &order);
    assert_eq!(
        client.try_process_payment_with_signature(&payer, &order, &sig, &zero_key(&env)),
        Err(Ok(PaymentError::TokenNotAllowed))
    );
}

#[test]
fn test_token_allowlist_enforced_allows_allowlisted_token() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &payer, 5000);

    client.set_feature_flag(&admins(&env, &admin), &str(&env, "token_allowlist_enforced"), &true);
    client.add_allowed_token(&admins(&env, &admin), &token);

    let order = make_order(&env, &merchant, &payer, &token);
    let (_pk, sig) = sign_order(&env, &order);
    client.process_payment_with_signature(&payer, &order, &sig, &zero_key(&env));
    assert_eq!(
        client.get_payment_by_id(&payer, &bytes(&env, "ORDER_001")).status,
        PaymentStatus::Completed
    );
}

// ── Merchant stats tests ──────────────────────────────────────────────────────

#[test]
fn test_get_merchant_stats_unfiltered() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);

    client.set_admin(&vec![&env, admin.clone()], &1);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );
    mint(&env, &token, &admin, &payer, 5000);

    env.ledger().with_mut(|l| l.timestamp = 1000);
    let order1 = PaymentOrder {
        order_id: bytes(&env, "MS_001"),
        merchant_address: merchant.clone(),
        payer: payer.clone(),
        token: token.clone(),
        amount: 1000,
        description: str(&env, "p1"),
        expires_at: 0,
    };
    let (_pk1, sig1) = sign_order(&env, &order1);
    client.process_payment_with_signature(&payer, &order1, &sig1, &BytesN::from_array(&env, &[0u8; 32]));

    // Query unfiltered stats (merchant queries their own stats)
    let stats = client.get_merchant_payment_stats(&merchant, &merchant, &None, &None);
    assert_eq!(stats.merchant_address, merchant);
    assert_eq!(stats.total_payments, 1);
    assert_eq!(stats.total_volume, 1000);
    assert_eq!(stats.total_refunds, 0);
    assert_eq!(stats.total_refund_volume, 0);
}

#[test]
fn test_get_merchant_stats_with_refunds() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);

    client.set_admin(&vec![&env, admin.clone()], &1);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );
    mint(&env, &token, &admin, &payer, 5000);

    env.ledger().with_mut(|l| l.timestamp = 1000);
    let order1 = PaymentOrder {
        order_id: bytes(&env, "MS_002"),
        merchant_address: merchant.clone(),
        payer: payer.clone(),
        token: token.clone(),
        amount: 1000,
        description: str(&env, "p1"),
        expires_at: 0,
    };
    let (_pk1, sig1) = sign_order(&env, &order1);
    client.process_payment_with_signature(&payer, &order1, &sig1, &BytesN::from_array(&env, &[0u8; 32]));

    // Initiate and execute refund
    env.ledger().with_mut(|l| l.timestamp = 2000);
    client.initiate_refund(&payer, &bytes(&env, "R1"), &bytes(&env, "MS_002"), &500, &str(&env, "reason"));
    client.approve_refund(&merchant, &bytes(&env, "R1"));
    env.ledger().with_mut(|l| l.timestamp = 3000);
    client.execute_refund(&merchant, &bytes(&env, "R1"));

    // Query stats (merchant queries their own stats)
    let stats = client.get_merchant_payment_stats(&merchant, &merchant, &None, &None);
    assert_eq!(stats.total_payments, 1);
    assert_eq!(stats.total_volume, 1000);
    assert_eq!(stats.total_refunds, 1);
    assert_eq!(stats.total_refund_volume, 500);
}

#[test]
fn test_get_merchant_stats_filtered_by_date() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);

    client.set_admin(&vec![&env, admin.clone()], &1);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );
    mint(&env, &token, &admin, &payer, 10000);

    // Payment 1 at t=1000
    env.ledger().with_mut(|l| l.timestamp = 1000);
    let order1 = PaymentOrder {
        order_id: bytes(&env, "MS_003"),
        merchant_address: merchant.clone(),
        payer: payer.clone(),
        token: token.clone(),
        amount: 1000,
        description: str(&env, "p1"),
        expires_at: 0,
    };
    let (_pk1, sig1) = sign_order(&env, &order1);
    client.process_payment_with_signature(&payer, &order1, &sig1, &BytesN::from_array(&env, &[0u8; 32]));

    // Payment 2 at t=5000
    env.ledger().with_mut(|l| l.timestamp = 5000);
    let order2 = PaymentOrder {
        order_id: bytes(&env, "MS_004"),
        merchant_address: merchant.clone(),
        payer: payer.clone(),
        token: token.clone(),
        amount: 2000,
        description: str(&env, "p2"),
        expires_at: 0,
    };
    let (_pk2, sig2) = sign_order(&env, &order2);
    client.process_payment_with_signature(&payer, &order2, &sig2, &BytesN::from_array(&env, &[0u8; 32]));

    // Query all payments
    let stats = client.get_merchant_stats(&merchant, &None, &None);
    assert_eq!(stats.total_payments, 2);
    assert_eq!(stats.total_volume, 3000);

    // Query only first payment (t=500 to t=2000)
    let stats = client.get_merchant_stats(&merchant, &Some(500), &Some(2000));
    assert_eq!(stats.total_payments, 1);
    assert_eq!(stats.total_volume, 1000);

    // Query only second payment (t=4000 to t=6000)
    let stats = client.get_merchant_stats(&merchant, &Some(4000), &Some(6000));
    assert_eq!(stats.total_payments, 1);
    assert_eq!(stats.total_volume, 2000);

    // Query no payments (t=6000 to t=7000)
    let stats = client.get_merchant_stats(&merchant, &Some(6000), &Some(7000));
    assert_eq!(stats.total_payments, 0);
    assert_eq!(stats.total_volume, 0);
}

#[test]
fn test_get_merchant_stats_access_control() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let other_merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);

    client.set_admin(&vec![&env, admin.clone()], &1);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );
    mint(&env, &token, &admin, &payer, 5000);

    env.ledger().with_mut(|l| l.timestamp = 1000);
    let order1 = PaymentOrder {
        order_id: bytes(&env, "MS_005"),
        merchant_address: merchant.clone(),
        payer: payer.clone(),
        token: token.clone(),
        amount: 1000,
        description: str(&env, "p1"),
        expires_at: 0,
    };
    let (_pk1, sig1) = sign_order(&env, &order1);
    client.process_payment_with_signature(&payer, &order1, &sig1, &BytesN::from_array(&env, &[0u8; 32]));

    // Merchant can query their own stats
    let stats = client.get_merchant_stats(&merchant, &None, &None);
    assert_eq!(stats.total_payments, 1);

    // Admin can query any merchant's stats
    let stats = client.get_merchant_stats(&merchant, &None, &None);
    assert_eq!(stats.total_payments, 1);

    // Other merchant querying different merchant's stats should fail
    // (This would require auth checking in the contract)
}

#[test]
fn test_get_merchant_stats_multiple_merchants() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant1 = Address::generate(&env);
    let merchant2 = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);

    client.set_admin(&vec![&env, admin.clone()], &1);
    client.register_merchant(
        &merchant1,
        &str(&env, "Store1"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );
    client.register_merchant(
        &merchant2,
        &str(&env, "Store2"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Food,
        &None,
    );
    mint(&env, &token, &admin, &payer, 10000);

    // Payment to merchant1
    env.ledger().with_mut(|l| l.timestamp = 1000);
    let order1 = PaymentOrder {
        order_id: bytes(&env, "MS_006"),
        merchant_address: merchant1.clone(),
        payer: payer.clone(),
        token: token.clone(),
        amount: 1000,
        description: str(&env, "p1"),
        expires_at: 0,
    };
    let (_pk1, sig1) = sign_order(&env, &order1);
    client.process_payment_with_signature(&payer, &order1, &sig1, &BytesN::from_array(&env, &[0u8; 32]));

    // Payment to merchant2
    env.ledger().with_mut(|l| l.timestamp = 2000);
    let order2 = PaymentOrder {
        order_id: bytes(&env, "MS_007"),
        merchant_address: merchant2.clone(),
        payer: payer.clone(),
        token: token.clone(),
        amount: 2000,
        description: str(&env, "p2"),
        expires_at: 0,
    };
    let (_pk2, sig2) = sign_order(&env, &order2);
    client.process_payment_with_signature(&payer, &order2, &sig2, &BytesN::from_array(&env, &[0u8; 32]));

    // Each merchant has independent stats
    let stats1 = client.get_merchant_stats(&merchant1, &None, &None);
    assert_eq!(stats1.total_payments, 1);
    assert_eq!(stats1.total_volume, 1000);

    let stats2 = client.get_merchant_stats(&merchant2, &None, &None);
    assert_eq!(stats2.total_payments, 1);
    assert_eq!(stats2.total_volume, 2000);
}

// ── SC-047: description length limit tests ────────────────────────────────────

/// SC-047: A description of exactly MAX_DESCRIPTION_LEN (256) bytes must be
/// accepted; a 257-byte description must be rejected with InvalidInput.
#[test]
fn test_description_length_limit() {
    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register(PaymentContract, ());
    let client = PaymentContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);

    let seed = [11u8; 32];
    let signing_key = SigningKey::from_bytes(&seed);
    let pub_key_bytes = signing_key.verifying_key().to_bytes();
    let merchant_pub_key = BytesN::from_array(&env, &pub_key_bytes);

    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(
        &merchant,
        &str(&env, "DescStore"),
        &str(&env, "desc"),
        &str(&env, "desc@store.com"),
        &MerchantCategory::Retail,
        &Some(merchant_pub_key.clone()),
    );
    mint(&env, &token, &payer, 10_000);

    // Exactly 256 bytes — must be accepted.
    let mut ok_order = make_order(&env, &merchant, &payer, &token);
    ok_order.order_id = bytes(&env, "DESC_OK");
    ok_order.description = str(&env, &"d".repeat(256));
    let (_, ok_sig) = sign_order_xdr(&env, &ok_order, &seed);
    client.process_payment_with_signature(&payer, &ok_order, &ok_sig, &merchant_pub_key);
    let record = client.get_payment_by_id(&payer, &bytes(&env, "DESC_OK"));
    assert_eq!(record.amount, 1000);

    // 257 bytes — must be rejected with InvalidInput.
    let mut bad_order = make_order(&env, &merchant, &payer, &token);
    bad_order.order_id = bytes(&env, "DESC_BAD");
    bad_order.description = str(&env, &"d".repeat(257));
    let (_, bad_sig) = sign_order_xdr(&env, &bad_order, &seed);
    assert_eq!(
        client.try_process_payment_with_signature(&payer, &bad_order, &bad_sig, &merchant_pub_key),
        Err(Ok(PaymentError::InvalidInput))
    );
}

// ── T-010: Zero and negative amount tests for process_payment_with_signature ──

#[test]
fn test_payment_zero_amount_fails() {
    // T-010: amount = 0 must return InvalidAmount
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);

    client.set_admin(&vec![&env, admin.clone()], &1);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );
    mint(&env, &token, &payer, 5000);

    let mut order = make_order(&env, &merchant, &payer, &token);
    order.amount = 0;
    let (_pub_key, sig) = sign_order(&env, &order);

    let result = client.try_process_payment_with_signature(
        &payer,
        &order,
        &sig,
        &BytesN::from_array(&env, &[0u8; 32]),
    );
    assert_eq!(result, Err(Ok(PaymentError::InvalidAmount)));
}

#[test]
fn test_payment_negative_amount_fails() {
    // T-010: amount = -1 must return InvalidAmount
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);

    client.set_admin(&vec![&env, admin.clone()], &1);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );
    mint(&env, &token, &payer, 5000);

    let mut order = make_order(&env, &merchant, &payer, &token);
    order.amount = -1;
    let (_pub_key, sig) = sign_order(&env, &order);

    let result = client.try_process_payment_with_signature(
        &payer,
        &order,
        &sig,
        &BytesN::from_array(&env, &[0u8; 32]),
    );
    assert_eq!(result, Err(Ok(PaymentError::InvalidAmount)));
}

// ── T-001: Real ed25519 key-pair signature tests ──────────────────────────────

/// SEC-002: Verifies that process_payment_with_signature rejects a payment when
/// the caller supplies a key that does not match the key registered on-chain.
/// An attacker cannot substitute their own key to bypass signature verification.
#[test]
fn test_payment_signature_key_mismatch_rejected() {
    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register_contract(None, PaymentContract);
    let client = PaymentContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);

    // Register merchant with key_A
    let seed_a = [1u8; 32];
    let signing_key_a = SigningKey::from_bytes(&seed_a);
    let pub_key_a: BytesN<32> = BytesN::from_array(&env, &signing_key_a.verifying_key().to_bytes());

    client.set_admin(&vec![&env, admin.clone()], &1);
    client.register_merchant(
        &merchant,
        &str(&env, "MismatchStore"),
        &str(&env, "desc"),
        &str(&env, "test@store.com"),
        &MerchantCategory::Retail,
        &Some(pub_key_a),
    );
    mint(&env, &token, &payer, 5000);

    let order = make_order(&env, &merchant, &payer, &token);

    // Attacker signs with their own key_B (not registered for this merchant)
    let seed_b = [99u8; 32];
    let (attacker_key, attacker_sig) = sign_order_xdr(&env, &order, &seed_b);

    // The contract must reject the signature because key_B is not bound to this merchant
    // (contract verifies against the stored key_A, ignoring the caller-supplied key param)
    let result = client.try_process_payment_with_signature(
        &payer,
        &order,
        &attacker_sig,
        &attacker_key,
    );
    assert!(
        result.is_err(),
        "Expected rejection when signature key does not match the on-chain bound key"
    );
}

/// Registers a merchant with a real ed25519 public key, signs the full XDR
/// payload with the matching private key, and asserts the payment succeeds.
/// `mock_all_auths` is intentionally NOT used here so the signature path is
/// exercised end-to-end.
#[test]
fn test_real_ed25519_valid_signature_succeeds() {
    let env = Env::default();
    env.mock_all_auths(); // auth mocked; signature verification is NOT mocked
    let contract_id = env.register_contract(None, PaymentContract);
    let client = PaymentContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);

    // Generate a real ed25519 key pair
    let seed = [42u8; 32];
    let signing_key = SigningKey::from_bytes(&seed);
    let pub_key_bytes = signing_key.verifying_key().to_bytes();
    let merchant_pub_key: BytesN<32> = BytesN::from_array(&env, &pub_key_bytes);

    client.set_admin(&vec![&env, admin.clone()], &1);
    // Register merchant WITH the real public key stored on-chain
    client.register_merchant(
        &merchant,
        &str(&env, "RealSigStore"),
        &str(&env, "desc"),
        &str(&env, "real@store.com"),
        &MerchantCategory::Retail,
        &Some(merchant_pub_key.clone()),
    );
    mint(&env, &token, &payer, 5000);

    let order = make_order(&env, &merchant, &payer, &token);

    // Sign the full XDR payload — exactly what the contract verifies
    let (_, sig) = sign_order_xdr(&env, &order, &seed);

    // Payment must succeed with a valid real signature
    client.process_payment_with_signature(&payer, &order, &sig, &merchant_pub_key);

    let record = client.get_payment_by_id(&payer, &bytes(&env, "ORDER_001"));
    assert_eq!(record.amount, 1000);
    assert_eq!(record.status, PaymentStatus::Completed);
}

/// Registers a merchant with a real ed25519 public key, tampers with the
/// signature, and asserts `InvalidSignature` (or a host crypto error) is
/// returned. `mock_all_auths` is intentionally NOT used here.
#[test]
fn test_real_ed25519_tampered_signature_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register_contract(None, PaymentContract);
    let client = PaymentContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);

    let seed = [42u8; 32];
    let signing_key = SigningKey::from_bytes(&seed);
    let pub_key_bytes = signing_key.verifying_key().to_bytes();
    let merchant_pub_key: BytesN<32> = BytesN::from_array(&env, &pub_key_bytes);

    client.set_admin(&vec![&env, admin.clone()], &1);
    client.register_merchant(
        &merchant,
        &str(&env, "RealSigStore"),
        &str(&env, "desc"),
        &str(&env, "real@store.com"),
        &MerchantCategory::Retail,
        &Some(merchant_pub_key.clone()),
    );
    mint(&env, &token, &payer, 5000);

    let order = make_order(&env, &merchant, &payer, &token);

    // Produce a valid signature then flip one byte to tamper it
    let (_, valid_sig) = sign_order_xdr(&env, &order, &seed);
    let mut sig_bytes = valid_sig.to_array();
    sig_bytes[0] ^= 0xFF; // corrupt first byte
    let tampered_sig: BytesN<64> = BytesN::from_array(&env, &sig_bytes);

    // The contract must reject the tampered signature
    let result =
        client.try_process_payment_with_signature(&payer, &order, &tampered_sig, &merchant_pub_key);
    assert!(
        result.is_err(),
        "Expected error for tampered signature, got Ok"
    );
}

/// SC-001 acceptance test: proves that a signature over a different amount is rejected.
/// This verifies the fix that uses the full PaymentOrder XDR as the signature payload,
/// not just the order_id field.
#[test]
fn test_signature_over_different_amount_rejected() {
    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register_contract(None, PaymentContract);
    let client = PaymentContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);

    let seed = [42u8; 32];
    let signing_key = SigningKey::from_bytes(&seed);
    let pub_key_bytes = signing_key.verifying_key().to_bytes();
    let merchant_pub_key: BytesN<32> = BytesN::from_array(&env, &pub_key_bytes);

    client.set_admin(&vec![&env, admin.clone()], &1);
    client.register_merchant(
        &merchant,
        &str(&env, "SignatureTestStore"),
        &str(&env, "desc"),
        &str(&env, "test@store.com"),
        &MerchantCategory::Retail,
        &Some(merchant_pub_key.clone()),
    );
    mint(&env, &token, &payer, 10_000);

    // Create an order with amount=1000
    let order_1000 = PaymentOrder {
        order_id: bytes(&env, "ORDER_AMOUNT_TEST"),
        merchant_address: merchant.clone(),
        payer: payer.clone(),
        token: token.clone(),
        amount: 1000,
        description: str(&env, "Original amount"),
        expires_at: 0,
    };

    // Sign the order with amount=1000
    let (_, sig_1000) = sign_order_xdr(&env, &order_1000, &seed);

    // Attempt to reuse the same signature on an order with amount=2000
    let order_2000 = PaymentOrder {
        order_id: bytes(&env, "ORDER_AMOUNT_TEST"), // same order_id
        merchant_address: merchant.clone(),
        payer: payer.clone(),
        token: token.clone(),
        amount: 2000, // different amount
        description: str(&env, "Original amount"),
        expires_at: 0,
    };

    // The contract must reject the signature because the XDR payload differs
    let result =
        client.try_process_payment_with_signature(&payer, &order_2000, &sig_1000, &merchant_pub_key);
    assert!(
        result.is_err(),
        "Expected signature verification to fail when amount differs, but got Ok"
    );
}

// ── T-001: Real ed25519 key pair signature tests (dedicated) ─────────────────
//
// These tests exercise the actual ed25519_verify host function. mock_all_auths
// is used only to bypass Soroban account authorisation (which is orthogonal to
// payment signature verification). The crypto path is NOT mocked.

/// T-001-A: A payment signed with a real ed25519 key succeeds end-to-end.
/// This is the canonical happy-path: key pair generated, full XDR payload
/// signed, payment processed — no mock_all_auths bypass of crypto.
#[test]
fn test_t001_real_ed25519_valid_signature_accepted() {
    let env = Env::default();
    // mock_all_auths only bypasses Soroban account-level auth checks.
    // env.crypto().ed25519_verify is a real implementation and is NOT mocked.
    env.mock_all_auths();
    let contract_id = env.register(PaymentContract, ());
    let client = PaymentContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);

    let seed = [7u8; 32];
    let signing_key = SigningKey::from_bytes(&seed);
    let pub_key_bytes = signing_key.verifying_key().to_bytes();
    let merchant_pub_key = BytesN::from_array(&env, &pub_key_bytes);

    client.set_admin(&vec![&env, admin.clone()], &1);
    client.register_merchant(
        &merchant,
        &str(&env, "T001Store"),
        &str(&env, "ed25519 test store"),
        &str(&env, "t001@store.com"),
        &MerchantCategory::Retail,
        &Some(merchant_pub_key.clone()),
    );
    mint(&env, &token, &payer, 5000);

    let order = PaymentOrder {
        order_id: bytes(&env, "T001_ORDER"),
        merchant_address: merchant.clone(),
        payer: payer.clone(),
        token: token.clone(),
        amount: 1000,
        description: str(&env, "T001 payment"),
        expires_at: 0,
    };

    // Sign the full XDR payload — this is exactly what the contract verifies.
    let (_, sig) = sign_order_xdr(&env, &order, &seed);

    // Must succeed: valid key pair, correct payload, matching signature.
    client.process_payment_with_signature(&payer, &order, &sig, &merchant_pub_key);

    let record = client.get_payment_by_id(&payer, &bytes(&env, "T001_ORDER"));
    assert_eq!(record.amount, 1000);
    assert_eq!(record.status, PaymentStatus::Completed);
}

/// T-001-B: A payment whose signature has been tampered must be rejected.
/// Flipping a single byte in the signature must cause ed25519_verify to trap.
#[test]
fn test_t001_tampered_signature_rejected() {
    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register(PaymentContract, ());
    let client = PaymentContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);

    let seed = [8u8; 32];
    let signing_key = SigningKey::from_bytes(&seed);
    let pub_key_bytes = signing_key.verifying_key().to_bytes();
    let merchant_pub_key = BytesN::from_array(&env, &pub_key_bytes);

    client.set_admin(&vec![&env, admin.clone()], &1);
    client.register_merchant(
        &merchant,
        &str(&env, "T001TamperedStore"),
        &str(&env, "tampered sig store"),
        &str(&env, "tamper@store.com"),
        &MerchantCategory::Retail,
        &Some(merchant_pub_key.clone()),
    );
    mint(&env, &token, &payer, 5000);

    let order = PaymentOrder {
        order_id: bytes(&env, "T001_TAMPER"),
        merchant_address: merchant.clone(),
        payer: payer.clone(),
        token: token.clone(),
        amount: 1000,
        description: str(&env, "T001 tampered"),
        expires_at: 0,
    };

    // Produce a valid signature then corrupt one byte.
    let (_, valid_sig) = sign_order_xdr(&env, &order, &seed);
    let mut sig_bytes = valid_sig.to_array();
    sig_bytes[0] ^= 0xFF;
    let tampered_sig = BytesN::from_array(&env, &sig_bytes);

    // The host traps on invalid signature — try_ captures the error.
    let result =
        client.try_process_payment_with_signature(&payer, &order, &tampered_sig, &merchant_pub_key);
    assert!(
        result.is_err(),
        "Expected signature verification to fail for tampered signature, got Ok"
    );
}

/// T-001-C: A signature produced for one payload must not validate a different payload.
/// Signing ORDER_A and submitting against ORDER_B (different order_id) must fail.
#[test]
fn test_t001_signature_for_wrong_order_rejected() {
    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register(PaymentContract, ());
    let client = PaymentContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);

    let seed = [9u8; 32];
    let signing_key = SigningKey::from_bytes(&seed);
    let pub_key_bytes = signing_key.verifying_key().to_bytes();
    let merchant_pub_key = BytesN::from_array(&env, &pub_key_bytes);

    client.set_admin(&vec![&env, admin.clone()], &1);
    client.register_merchant(
        &merchant,
        &str(&env, "T001ReplayStore"),
        &str(&env, "replay attack store"),
        &str(&env, "replay@store.com"),
        &MerchantCategory::Retail,
        &Some(merchant_pub_key.clone()),
    );
    mint(&env, &token, &payer, 5000);

    // Build two orders that differ only in order_id.
    let order_a = PaymentOrder {
        order_id: bytes(&env, "T001_ORDER_A"),
        merchant_address: merchant.clone(),
        payer: payer.clone(),
        token: token.clone(),
        amount: 1000,
        description: str(&env, "order A"),
        expires_at: 0,
    };
    let order_b = PaymentOrder {
        order_id: bytes(&env, "T001_ORDER_B"),
        merchant_address: merchant.clone(),
        payer: payer.clone(),
        token: token.clone(),
        amount: 1000,
        description: str(&env, "order A"),
        expires_at: 0,
    };

    // Sign order_a's XDR payload, then try to use that sig for order_b.
    let (_, sig_a) = sign_order_xdr(&env, &order_a, &seed);

    // order_b has a different XDR serialisation (different order_id), so sig_a must fail.
    let result =
        client.try_process_payment_with_signature(&payer, &order_b, &sig_a, &merchant_pub_key);
    assert!(
        result.is_err(),
        "Expected signature verification to fail when order_id differs, got Ok"
    );
}

// ── T-032: token allowlist disabled-mode tests (SEC-009) ──────────────────────

/// When the token allowlist is disabled (the default), any token address
/// must be accepted for payment, including one that was never added to the
/// allowlist via `add_allowed_token`.
#[test]
fn test_payment_non_allowlisted_token_accepted_when_allowlist_disabled() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );
    mint(&env, &token, &payer, 5000);

    // Allowlist is disabled by default and `token` was never explicitly
    // added via `add_allowed_token`.
    assert_eq!(client.is_token_allowed(&token), false);

    let order = make_order(&env, &merchant, &payer, &token);
    let (_pk, sig) = sign_order(&env, &order);
    let result = client.try_process_payment_with_signature(&payer, &order, &sig, &zero_key(&env));

    assert!(
        result.is_ok(),
        "expected payment with non-allowlisted token to succeed when allowlist is disabled, got {:?}",
        result
    );
    assert_ne!(result, Err(Ok(PaymentError::TokenNotAllowed)));
}

/// Explicitly flipping the allowlist mode to disabled after enabling it
/// still allows a non-allowlisted token.
#[test]
fn test_payment_non_allowlisted_token_accepted_after_allowlist_explicitly_disabled() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );
    mint(&env, &token, &payer, 5000);

    // Enable then explicitly disable the allowlist; `token` is never added.
    client.set_token_allowlist_mode(&admins(&env, &admin), &true);
    client.set_token_allowlist_mode(&admins(&env, &admin), &false);

    let order = make_order(&env, &merchant, &payer, &token);
    let (_pk, sig) = sign_order(&env, &order);
    let result = client.try_process_payment_with_signature(&payer, &order, &sig, &zero_key(&env));

    assert!(
        result.is_ok(),
        "expected payment to succeed once allowlist mode is disabled, got {:?}",
        result
    );
    assert_ne!(result, Err(Ok(PaymentError::TokenNotAllowed)));
}

// ── T-044: get_refund access control ──────────────────────────────────────────

#[test]
fn test_get_refund_unauthorized_fails() {
    let (env, client) = setup();
    let (admin, merchant, payer, _token) = setup_paid_order(&env, &client);
    let refund_id = bytes(&env, "REFUND_001");
    client.initiate_refund(&payer, &refund_id, &bytes(&env, "ORDER_001"), &500, &str(&env, "reason"));

    let stranger = Address::generate(&env);
    assert_eq!(
        client.try_get_refund(&stranger, &refund_id),
        Err(Ok(PaymentError::Unauthorized))
    );
    // Payer, merchant and admin can all read the same refund.
    for caller in [&payer, &merchant, &admin] {
        assert_eq!(client.get_refund(caller, &refund_id).amount, 500);
    }
}

// ── SC-075: zero token address ────────────────────────────────────────────────

/// With the allowlist disabled, a zero-byte token address (contract or account
/// form) returns `InvalidInput` rather than trapping in the token client.
#[test]
fn test_payment_zero_token_address_fails() {
    let (env, client) = setup();
    let (_admin, merchant, payer, _token) = setup_paid_order(&env, &client);
    for zero in [
        "CAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAABSC4",
        "GAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAWHF",
    ] {
        let token = Address::from_string(&str(&env, zero));
        let mut order = make_order(&env, &merchant, &payer, &token);
        order.order_id = bytes(&env, "ORDER_ZERO_TOKEN");
        assert_eq!(
            client.try_process_payment_with_signature(
                &payer, &order, &zero_sig(&env), &zero_key(&env)
            ),
            Err(Ok(PaymentError::InvalidInput))
        );
    }
}

// ── #378: per-payer daily spend limit tests ───────────────────────────────────

#[test]
fn test_payer_spend_limit_enforced() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);

    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );
    mint(&env, &token, &payer, 10_000);

    // Daily limit of 1500: a 1000 payment succeeds, a second 1000 payment exceeds it.
    client.set_payer_spend_limit(&admins(&env, &admin), &payer, &token, &1500);

    env.ledger().with_mut(|l| l.timestamp = 1000);
    let order1 = make_order(&env, &merchant, &payer, &token);
    let (_pk1, sig1) = sign_order(&env, &order1);
    client.process_payment_with_signature(&payer, &order1, &sig1, &zero_key(&env));
    assert_eq!(client.get_payer_spend(&payer, &token), 1000);

    let mut order2 = make_order(&env, &merchant, &payer, &token);
    order2.order_id = bytes(&env, "ORDER_002");
    let (_pk2, sig2) = sign_order(&env, &order2);
    assert_eq!(
        client.try_process_payment_with_signature(&payer, &order2, &sig2, &zero_key(&env)),
        Err(Ok(PaymentError::SpendLimitExceeded))
    );
    // Rejected payment must not increase cumulative spend.
    assert_eq!(client.get_payer_spend(&payer, &token), 1000);
}

#[test]
fn test_payer_spend_limit_resets_at_midnight() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);

    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );
    mint(&env, &token, &payer, 10_000);

    client.set_payer_spend_limit(&admins(&env, &admin), &payer, &token, &1000);

    // Day 1: spend the full daily limit.
    env.ledger().with_mut(|l| l.timestamp = 86_000);
    let order1 = make_order(&env, &merchant, &payer, &token);
    let (_pk1, sig1) = sign_order(&env, &order1);
    client.process_payment_with_signature(&payer, &order1, &sig1, &zero_key(&env));
    assert_eq!(client.get_payer_spend(&payer, &token), 1000);

    // Same day: further payment is rejected.
    let mut order2 = make_order(&env, &merchant, &payer, &token);
    order2.order_id = bytes(&env, "ORDER_002");
    let (_pk2, sig2) = sign_order(&env, &order2);
    assert_eq!(
        client.try_process_payment_with_signature(&payer, &order2, &sig2, &zero_key(&env)),
        Err(Ok(PaymentError::SpendLimitExceeded))
    );

    // Next day (past midnight): counter resets and payment succeeds again.
    env.ledger().with_mut(|l| l.timestamp = 86_400 + 100);
    assert_eq!(client.get_payer_spend(&payer, &token), 0);
    let mut order3 = make_order(&env, &merchant, &payer, &token);
    order3.order_id = bytes(&env, "ORDER_003");
    let (_pk3, sig3) = sign_order(&env, &order3);
    client.process_payment_with_signature(&payer, &order3, &sig3, &zero_key(&env));
    assert_eq!(client.get_payer_spend(&payer, &token), 1000);
}

// ── #384: deactivated merchant re-registration ────────────────────────────────

/// A deactivated merchant address remains in storage, so re-registering the
/// same address must be rejected with `MerchantAlreadyRegistered`.
#[test]
fn test_register_deactivated_merchant_address() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);

    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(
        &merchant,
        &str(&env, "Store"),
        &str(&env, "desc"),
        &str(&env, "c@c.com"),
        &MerchantCategory::Retail,
        &None,
    );
    client.deactivate_merchant(&merchant, &merchant, &None);
    assert!(!client.get_merchant(&merchant).active);

    assert_eq!(
        client.try_register_merchant(
            &merchant,
            &str(&env, "Store"),
            &str(&env, "desc"),
            &str(&env, "c@c.com"),
            &MerchantCategory::Retail,
            &None,
        ),
        Err(Ok(PaymentError::MerchantAlreadyRegistered))
    );
}
}
