// SPDX-License-Identifier: MIT
//! Access-control tests for `get_payment_receipt` (SC-074 / issue #467).

use soroban_sdk::{testutils::Address as _, vec, Address, Bytes, Env, String};

use crate::{
    error::PaymentError,
    storage,
    types::{
        AdminConfig, Merchant, MerchantCategory, MerchantTier, PaymentRecord, PaymentStatus,
    },
    PaymentContract, PaymentContractClient,
};

struct Fixture {
    env: Env,
    client: PaymentContractClient<'static>,
    admins: [Address; 2],
    merchant: Address,
    payer: Address,
    order_id: Bytes,
}

/// Seeds one payment directly in storage, so only the query is under test.
fn setup() -> Fixture {
    let env = Env::default();
    let contract_id = env.register(PaymentContract, ());
    let client = PaymentContractClient::new(&env, &contract_id);
    let admins = [Address::generate(&env), Address::generate(&env)];
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let order_id = Bytes::from_slice(&env, b"ORDER_001");

    env.as_contract(&contract_id, || {
        storage::set_admin(&env, &admins[0]);
        storage::set_admin_config(
            &env,
            &AdminConfig {
                admins: vec![&env, admins[0].clone(), admins[1].clone()],
                threshold: 1,
            },
        );
        storage::save_merchant(
            &env,
            &Merchant {
                address: merchant.clone(),
                name: String::from_str(&env, "Test Store"),
                description: String::from_str(&env, "A store"),
                contact_info: String::from_str(&env, "store@example.com"),
                category: MerchantCategory::Retail,
                active: true,
                registered_at: 0,
                signing_public_key: None,
                tier: MerchantTier::Unverified,
            },
        );
        storage::save_payment(
            &env,
            &PaymentRecord {
                order_id: order_id.clone(),
                merchant_address: merchant.clone(),
                payer: payer.clone(),
                token: Address::generate(&env),
                amount: 1_000,
                refunded_amount: 0,
                pending_refund_amount: 0,
                status: PaymentStatus::Completed,
                paid_at: 42,
                description: String::from_str(&env, "Order"),
                metadata: None,
            },
        );
    });

    Fixture { env, client, admins, merchant, payer, order_id }
}

#[test]
fn test_receipt_accessible_to_payer_merchant_and_admins() {
    let f = setup();
    f.env.mock_all_auths();
    for caller in [&f.payer, &f.merchant, &f.admins[0], &f.admins[1]] {
        let receipt = f.client.get_payment_receipt(caller, &f.order_id);
        assert_eq!(receipt.order_id, f.order_id);
        assert_eq!(receipt.payer, f.payer);
        assert_eq!(receipt.merchant_address, f.merchant);
        assert_eq!(receipt.merchant_name, String::from_str(&f.env, "Test Store"));
        assert_eq!(receipt.amount, 1_000);
        assert_eq!(receipt.paid_at, 42);
    }
}

#[test]
fn test_receipt_unrelated_caller_unauthorized() {
    let f = setup();
    f.env.mock_all_auths();
    let stranger = Address::generate(&f.env);
    assert_eq!(
        f.client.try_get_payment_receipt(&stranger, &f.order_id),
        Err(Ok(PaymentError::Unauthorized))
    );
}

/// Naming the payer as `caller` is not enough: the payer must have signed.
#[test]
fn test_receipt_requires_caller_authentication() {
    let f = setup();
    assert!(f.client.try_get_payment_receipt(&f.payer, &f.order_id).is_err());
}

#[test]
fn test_receipt_unknown_order_not_found() {
    let f = setup();
    f.env.mock_all_auths();
    assert_eq!(
        f.client.try_get_payment_receipt(&f.payer, &Bytes::from_slice(&f.env, b"NOPE")),
        Err(Ok(PaymentError::PaymentNotFound))
    );
}
