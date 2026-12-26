// SPDX-License-Identifier: MIT
//! SC-079: a merchant signature is bound to every field of the `PaymentOrder`.
//!
//! `helper::verify_signature` uses the host's `ed25519_verify`, which aborts the
//! invocation on a mismatch instead of returning a contract error. Callers
//! therefore see `Err(Err(_))` (a host failure), not
//! `PaymentError::InvalidSignature`. Matching on that shape also proves the
//! order was not rejected earlier by ordinary validation (`Err(Ok(_))`).

#![cfg(test)]

extern crate alloc;
use alloc::vec;

use ed25519_dalek::{Signer, SigningKey};
use proptest::prelude::*;
use soroban_sdk::{
    testutils::Address as _,
    token::{StellarAssetClient, TokenClient},
    xdr::ToXdr,
    Address, Bytes, BytesN, Env, Map, String,
};

use crate::{
    storage,
    types::{MerchantCategory, PaymentOrder},
    PaymentContract, PaymentContractClient,
};

const BALANCE: i128 = 1_000_000;

struct Fixture {
    env: Env,
    client: PaymentContractClient<'static>,
    order: PaymentOrder,
    signature: BytesN<64>,
    public_key: BytesN<32>,
}

fn register_merchant(
    env: &Env,
    client: &PaymentContractClient,
    public_key: &BytesN<32>,
) -> Address {
    let merchant = Address::generate(env);
    client.register_merchant(
        &merchant,
        &String::from_str(env, "Store"),
        &String::from_str(env, "desc"),
        &String::from_str(env, "c@c.com"),
        &MerchantCategory::Retail,
        &Some(public_key.clone()),
    );
    merchant
}

fn funded_token(env: &Env, payer: &Address) -> Address {
    let token = env
        .register_stellar_asset_contract_v2(Address::generate(env))
        .address();
    StellarAssetClient::new(env, &token).mint(payer, &BALANCE);
    token
}

/// Build an order for `amount`, signed by the registered merchant key.
fn signed_order(amount: i128) -> Fixture {
    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register(PaymentContract, ());
    let client = PaymentContractClient::new(&env, &contract_id);

    let signing_key = SigningKey::from_bytes(&[42u8; 32]);
    let public_key = BytesN::from_array(&env, &signing_key.verifying_key().to_bytes());
    let merchant_address = register_merchant(&env, &client, &public_key);
    let payer = Address::generate(&env);
    let token = funded_token(&env, &payer);

    let order = PaymentOrder {
        order_id: Bytes::from_slice(&env, b"ORDER_001"),
        merchant_address,
        payer,
        token,
        amount,
        description: String::from_str(&env, "Test order"),
        expires_at: 0,
        metadata: None,
    };
    let xdr = order.clone().to_xdr(&env);
    let mut payload = vec![0u8; xdr.len() as usize];
    xdr.copy_into_slice(&mut payload);
    let signature = BytesN::from_array(&env, &signing_key.sign(&payload).to_bytes());

    Fixture {
        env,
        client,
        order,
        signature,
        public_key,
    }
}

impl Fixture {
    /// Submit `tampered` with the original signature and assert that signature
    /// verification rejects it without recording a payment or moving funds.
    fn assert_rejected(&self, tampered: &PaymentOrder) {
        assert_ne!(tampered, &self.order);
        let result = self.client.try_process_payment_with_signature(
            &tampered.payer,
            tampered,
            &self.signature,
            &self.public_key,
        );
        assert!(
            matches!(result, Err(Err(_))),
            "expected a signature failure, got {:?}",
            result
        );
        self.env.as_contract(&self.client.address, || {
            assert!(storage::get_payment(&self.env, &tampered.order_id).is_none());
        });
        assert_eq!(
            TokenClient::new(&self.env, &tampered.token).balance(&tampered.payer),
            BALANCE
        );
    }

    /// Control: the untouched order is accepted with the same signature.
    fn assert_original_accepted(&self) {
        self.client.process_payment_with_signature(
            &self.order.payer,
            &self.order,
            &self.signature,
            &self.public_key,
        );
    }
}

#[test]
fn test_sc079_amount_substitution_rejected() {
    let f = signed_order(100);
    let mut tampered = f.order.clone();
    tampered.amount = 200;
    f.assert_rejected(&tampered);
    f.assert_original_accepted();
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Changing any single field after signing invalidates the signature. Each
    /// replacement is otherwise valid, so only the signature can reject it.
    #[test]
    fn prop_sc079_modifying_any_field_invalidates_signature(
        field in 0usize..8,
        amount in 1i128..100_000,
        delta in 1i128..100_000,
        suffix in "[A-Za-z0-9_-]{1,32}",
        expires_at in 1u64..=u64::MAX,
    ) {
        let f = signed_order(amount);
        let env = &f.env;
        let mut tampered = f.order.clone();
        match field {
            0 => tampered.order_id.append(&Bytes::from_slice(env, suffix.as_bytes())),
            1 => tampered.merchant_address = register_merchant(env, &f.client, &f.public_key),
            2 => {
                tampered.payer = Address::generate(env);
                StellarAssetClient::new(env, &tampered.token).mint(&tampered.payer, &BALANCE);
            }
            3 => tampered.token = funded_token(env, &tampered.payer),
            4 => tampered.amount += delta,
            5 => tampered.description = String::from_str(env, &suffix),
            6 => tampered.expires_at = expires_at,
            _ => {
                let mut metadata = Map::new(env);
                metadata.set(String::from_str(env, "sku"), String::from_str(env, &suffix));
                tampered.metadata = Some(metadata);
            }
        }
        f.assert_rejected(&tampered);
        f.assert_original_accepted();
    }
}
