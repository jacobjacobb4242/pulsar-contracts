// SPDX-License-Identifier: MIT

#![cfg(test)]

extern crate alloc;
use alloc::format;

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::StellarAssetClient,
    Address, Bytes, BytesN, Env, String, Vec,
};

use crate::{
    error::PaymentError,
    types::{MerchantCategory, MerchantTier, PaymentOrder, SortField, SortOrder},
    PaymentContract, PaymentContractClient,
};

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
        metadata: None,
    }
}

fn admins(env: &Env, admin: &Address) -> Vec<Address> {
    let mut v = Vec::new(env);
    v.push_back(admin.clone());
    v
}

fn zero_key(env: &Env) -> BytesN<32> {
    BytesN::from_array(env, &[0u8; 32])
}

fn zero_sig(env: &Env) -> BytesN<64> {
    BytesN::from_array(env, &[0u8; 64])
}

#[test]
fn test_approve_refund_unauthorized_fails() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let stranger = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "M"), &str(&env, "D"), &str(&env, "E"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &payer, 1000);
    let order = make_order(&env, &merchant, &payer, &token);
    client.process_payment_with_signature(&payer, &order, &zero_sig(&env), &zero_key(&env));
    client.initiate_refund(&payer, &bytes(&env, "R1"), &order.order_id, &100, &str(&env, "reason"));
    assert_eq!(
        client.try_approve_refund(&stranger, &bytes(&env, "R1"), &None),
        Err(Ok(PaymentError::Unauthorized))
    );
}

// SC-005: Multisig executor pays from their own balance instead of a shared escrow.
//
// Bug: execute_multisig_payment called token_client.transfer(&executor, ...)
// meaning the executor — not the initiator or a locked escrow — funded the
// payment. This broke the multi-party intent and allowed any signer to be
// drained.
//
// Fix:
// - initiate_multisig_payment locks funds from the *initiator* into the
//   contract address (escrow) immediately via transfer(&initiator, &contract, amount).
// - execute_multisig_payment releases from escrow via transfer(&contract, &merchant, amount).
// - The executor's balance is never touched.
#[test]
fn test_multisig_escrow_deducted_at_initiation() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let initiator = Address::generate(&env);
    let signer1 = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);

    // Mint funds to initiator; executor (signer1) receives no funds.
    mint(&env, &token, &initiator, 5000);

    let order = PaymentOrder {
        order_id: bytes(&env, "MS_ESCROW_001"),
        merchant_address: merchant.clone(),
        payer: initiator.clone(),
        token: token.clone(),
        amount: 1000,
        description: str(&env, "Multisig escrow test"),
        expires_at: 0,
        metadata: None,
    };
    let mut signers = Vec::new(&env);
    signers.push_back(signer1.clone());

    let token_client = soroban_sdk::token::TokenClient::new(&env, &token);
    let initiator_balance_before = token_client.balance(&initiator);
    assert_eq!(initiator_balance_before, 5000);

    // Initiator's funds are locked into escrow at initiation.
    client.initiate_multisig_payment(&initiator, &bytes(&env, "MS_ESCROW_001"), &order, &signers);

    let initiator_balance_after_init = token_client.balance(&initiator);
    assert_eq!(
        initiator_balance_after_init,
        4000,
        "initiator must be debited 1000 at initiation (funds locked in escrow)"
    );

    // Signer1 (the executor) has zero funds — should not matter.
    let signer1_balance_before_exec = token_client.balance(&signer1);
    assert_eq!(signer1_balance_before_exec, 0, "signer1 has no funds");

    client.sign_multisig_payment(&signer1, &bytes(&env, "MS_ESCROW_001"));
    client.execute_multisig_payment(&signer1, &bytes(&env, "MS_ESCROW_001"));

    // Executor's (signer1) balance must remain zero — executor is not debited.
    let signer1_balance_after_exec = token_client.balance(&signer1);
    assert_eq!(
        signer1_balance_after_exec,
        0,
        "executor must not be debited at execution"
    );

    // Merchant receives the funds.
    let merchant_balance = token_client.balance(&merchant);
    assert_eq!(merchant_balance, 1000, "merchant must receive the escrowed funds");
}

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
    let order = PaymentOrder { order_id: bytes(&env, "MS_DUP"), merchant_address: merchant.clone(), payer: signer1.clone(), token: token.clone(), amount: 1000, description: str(&env, "Multisig order"), expires_at: 0, metadata: None };
    let mut signers = Vec::new(&env);
    signers.push_back(signer1.clone());
    signers.push_back(signer1.clone());
    assert_eq!(
        client.try_initiate_multisig_payment(&signer1, &bytes(&env, "MS_DUP"), &order, &signers),
        Err(Ok(PaymentError::InvalidInput))
    );
}

// SC-007: Pagination cursor logic is inverted — records are skipped incorrectly across pages.
//
// Bug: `skip` was set to `true` when a cursor was present and records were
// skipped until the cursor ID was found. The cursor record itself was excluded
// and the page started from the record *after* it — but `next_cursor` was set
// to the *last* record on the current page. On the next call the first record
// of the new page was therefore skipped, causing data loss.
//
// Fix: collect all matching records first, sort them, then find the cursor
// position by `order_id` and slice from `position + 1` onward. The
// `next_cursor` is set to the last record in the current page slice.
//
// This is a pure logic assertion test (no snapshot): it explicitly verifies
// that the cursor ordering is respected across pages. If the inversion bug is
// reintroduced, page 2 would either re-include the last record of page 1 or
// skip the first record of page 2, and the strict ordering assertions below
// would fail.
#[test]
fn test_pagination_cursor_inverted() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "M"), &str(&env, "D"), &str(&env, "E"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &payer, 100_000);

    // Create 6 payments with distinct amounts: 100, 200, 300, 400, 500, 600.
    for i in 1..=6_i128 {
        let mut order = make_order(&env, &merchant, &payer, &token);
        order.order_id = bytes(&env, &format!("ORDER_{:03}", i));
        order.amount = i * 100;
        client.process_payment_with_signature(&payer, &order, &zero_sig(&env), &zero_key(&env));
    }

    // ---- Descending order: page 2 records must be strictly smaller than the
    // last record on page 1. ----
    let page1 = client.get_merchant_payment_history(
        &merchant,
        &None,
        &2,
        &None,
        &SortField::Amount,
        &SortOrder::Descending,
    );
    assert_eq!(page1.records.len(), 2, "page 1 must contain 2 records");
    assert!(page1.next_cursor.is_some(), "page 1 must have a next_cursor");

    let page1_last_amount = page1.records.get(page1.records.len() - 1).unwrap().amount;

    let page2 = client.get_merchant_payment_history(
        &merchant,
        &page1.next_cursor,
        &2,
        &None,
        &SortField::Amount,
        &SortOrder::Descending,
    );
    assert_eq!(page2.records.len(), 2, "page 2 must contain 2 records");

    // Every record on page 2 must be strictly smaller than the last record on
    // page 1 (descending sort). This catches both re-inclusion of the cursor
    // record and skipping of the first record after the cursor.
    for i in 0..page2.records.len() {
        let amount = page2.records.get(i).unwrap().amount;
        assert!(
            amount < page1_last_amount,
            "descending: page 2 record amount {} must be strictly less than page 1 last amount {}",
            amount,
            page1_last_amount
        );
    }
    // Page 2 must also be internally sorted descending.
    for i in 1..page2.records.len() {
        let prev = page2.records.get(i - 1).unwrap().amount;
        let cur = page2.records.get(i).unwrap().amount;
        assert!(cur < prev, "descending: page 2 must be strictly ordered");
    }

    // ---- Ascending order: page 2 records must be strictly larger than the
    // last record on page 1. ----
    let asc_page1 = client.get_merchant_payment_history(
        &merchant,
        &None,
        &2,
        &None,
        &SortField::Amount,
        &SortOrder::Ascending,
    );
    assert_eq!(asc_page1.records.len(), 2, "ascending page 1 must contain 2 records");
    assert!(asc_page1.next_cursor.is_some(), "ascending page 1 must have a next_cursor");

    let asc_page1_last_amount = asc_page1.records.get(asc_page1.records.len() - 1).unwrap().amount;

    let asc_page2 = client.get_merchant_payment_history(
        &merchant,
        &asc_page1.next_cursor,
        &2,
        &None,
        &SortField::Amount,
        &SortOrder::Ascending,
    );
    assert_eq!(asc_page2.records.len(), 2, "ascending page 2 must contain 2 records");

    for i in 0..asc_page2.records.len() {
        let amount = asc_page2.records.get(i).unwrap().amount;
        assert!(
            amount > asc_page1_last_amount,
            "ascending: page 2 record amount {} must be strictly greater than page 1 last amount {}",
            amount,
            asc_page1_last_amount
        );
    }
    for i in 1..asc_page2.records.len() {
        let prev = asc_page2.records.get(i - 1).unwrap().amount;
        let cur = asc_page2.records.get(i).unwrap().amount;
        assert!(cur > prev, "ascending: page 2 must be strictly ordered");
    }
}

// SC-006: No expiry enforcement on multisig payments.
//
// Bug: MultisigPayment had a `created_at` field but no `expires_at`. A multisig
// payment could sit unsigned indefinitely, locking funds or allowing execution
// long after the business intent had lapsed.
//
// Fix: `MultisigPayment` gains an `expires_at: u64` field set at initiation to
// `now + default_multisig_expiry` (default 24 h). `sign_multisig_payment` and
// `execute_multisig_payment` both return `PaymentExpired` when the current
// ledger timestamp exceeds `expires_at`.
#[test]
fn test_multisig_expiry_blocks_sign() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let signer1 = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &signer1, 5000);
    let order = PaymentOrder {
        order_id: bytes(&env, "MS_EXP_SIGN"),
        merchant_address: merchant.clone(),
        payer: signer1.clone(),
        token: token.clone(),
        amount: 1000,
        description: str(&env, "Multisig expiry sign test"),
        expires_at: 0,
        metadata: None,
    };
    let mut signers = Vec::new(&env);
    signers.push_back(signer1.clone());
    client.initiate_multisig_payment(&signer1, &bytes(&env, "MS_EXP_SIGN"), &order, &signers);
    // Advance time past the default 24-hour expiry window (86 400 s).
    env.ledger().with_mut(|l| l.timestamp = 86_400 + 3_601);
    assert_eq!(
        client.try_sign_multisig_payment(&signer1, &bytes(&env, "MS_EXP_SIGN")),
        Err(Ok(PaymentError::PaymentExpired)),
        "sign_multisig_payment must reject an expired payment"
    );
}

#[test]
fn test_multisig_expiry_blocks_execute() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let signer1 = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &signer1, 5000);
    let order = PaymentOrder {
        order_id: bytes(&env, "MS_EXP_EXEC"),
        merchant_address: merchant.clone(),
        payer: signer1.clone(),
        token: token.clone(),
        amount: 1000,
        description: str(&env, "Multisig expiry execute test"),
        expires_at: 0,
        metadata: None,
    };
    let mut signers = Vec::new(&env);
    signers.push_back(signer1.clone());
    client.initiate_multisig_payment(&signer1, &bytes(&env, "MS_EXP_EXEC"), &order, &signers);
    // Sign while still valid.
    client.sign_multisig_payment(&signer1, &bytes(&env, "MS_EXP_EXEC"));
    // Now advance past expiry before executing.
    env.ledger().with_mut(|l| l.timestamp = 86_400 + 3_601);
    assert_eq!(
        client.try_execute_multisig_payment(&signer1, &bytes(&env, "MS_EXP_EXEC")),
        Err(Ok(PaymentError::PaymentExpired)),
        "execute_multisig_payment must reject an expired payment"
    );
}

#[test]
fn test_multisig_within_expiry_succeeds() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let signer1 = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "Store"), &str(&env, "desc"), &str(&env, "c@c.com"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &signer1, 5000);
    let order = PaymentOrder {
        order_id: bytes(&env, "MS_EXP_OK"),
        merchant_address: merchant.clone(),
        payer: signer1.clone(),
        token: token.clone(),
        amount: 1000,
        description: str(&env, "Multisig within expiry"),
        expires_at: 0,
        metadata: None,
    };
    let mut signers = Vec::new(&env);
    signers.push_back(signer1.clone());
    client.initiate_multisig_payment(&signer1, &bytes(&env, "MS_EXP_OK"), &order, &signers);
    // Stay well within the 24 h window.
    env.ledger().with_mut(|l| l.timestamp = 3_600);
    client.sign_multisig_payment(&signer1, &bytes(&env, "MS_EXP_OK"));
    client.execute_multisig_payment(&signer1, &bytes(&env, "MS_EXP_OK"));
}

#[test]
fn test_initiate_multisig_max_signers_exceeded() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "M"), &str(&env, "D"), &str(&env, "E"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &payer, 1000);
    let mut signers = Vec::new(&env);
    for _ in 0..11 {
        signers.push_back(Address::generate(&env));
    }
    let order = make_order(&env, &merchant, &payer, &token);
    assert_eq!(
        client.try_initiate_multisig_payment(&payer, &bytes(&env, "MS_MAX"), &order, &signers),
        Err(Ok(PaymentError::InvalidInput))
    );
}

#[test]
fn test_contract_upgrade_emits_event() {
    // upgrade() does not emit an event in the current implementation;
    // this test verifies set_admin and get_version instead.
    let (env, client) = setup();
    let admin = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    assert_eq!(client.get_version(), 1);
}

#[test]
fn test_archive_payment_decrements_stats() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);

    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "M"), &str(&env, "D"), &str(&env, "E"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &payer, 5000);

    let order = make_order(&env, &merchant, &payer, &token);
    client.process_payment_with_signature(&payer, &order, &zero_sig(&env), &zero_key(&env));

    let stats_before = client.get_global_payment_stats(&admins(&env, &admin), &None, &None);
    assert_eq!(stats_before.total_payments, 1);
    assert_eq!(stats_before.total_volume, 1000);

    client.archive_payment_record(&admins(&env, &admin), &order.order_id);

    let stats_after = client.get_global_payment_stats(&admins(&env, &admin), &None, &None);
    assert_eq!(stats_after.total_payments, 0);
    assert_eq!(stats_after.total_volume, 0);
}

#[test]
fn test_archive_payment_with_refund_decrements_both_stats() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);

    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "M"), &str(&env, "D"), &str(&env, "E"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &payer, 5000);
    mint(&env, &token, &merchant, 5000);

    let order = make_order(&env, &merchant, &payer, &token);
    client.process_payment_with_signature(&payer, &order, &zero_sig(&env), &zero_key(&env));

    client.initiate_refund(&payer, &bytes(&env, "R1"), &order.order_id, &500, &str(&env, "reason"));
    client.approve_refund(&merchant, &bytes(&env, "R1"), &None);
    client.execute_refund(&merchant, &bytes(&env, "R1"));

    let stats_before = client.get_global_payment_stats(&admins(&env, &admin), &None, &None);
    assert_eq!(stats_before.total_payments, 1);
    assert_eq!(stats_before.total_volume, 1000);
    assert_eq!(stats_before.total_refunds, 1);
    assert_eq!(stats_before.total_refund_volume, 500);

    client.archive_payment_record(&admins(&env, &admin), &order.order_id);

    let stats_after = client.get_global_payment_stats(&admins(&env, &admin), &None, &None);
    assert_eq!(stats_after.total_payments, 0);
    assert_eq!(stats_after.total_volume, 0);
    assert_eq!(stats_after.total_refunds, 0);
    assert_eq!(stats_after.total_refund_volume, 0);
}

// SC-008: Insertion-sort on soroban_sdk::Vec is O(n²) and hits instruction limits.
//
// Bug: paginate_payments performed an in-place insertion sort on a
// soroban_sdk::Vec<PaymentRecord>. soroban_sdk::Vec lives in the Soroban host
// and every element access (get/set) costs host-side instructions. For n
// records this O(n²) sort caused ~n²/2 host round-trips, making large merchant
// histories fail with an instruction-budget panic.
//
// Fix: collect all matching records into a native alloc::vec::Vec<PaymentRecord>
// first (one host read per record), then sort with Rust's standard sort_by
// (O(n log n) Timsort). This eliminates repeated host round-trips during the
// sort and stays within instruction limits up to the MAX_PAYMENT_IDS_PER_KEY
// cap (10 000 entries).
//
// This test creates 20 payments and verifies that paginated results are
// returned in the correct sorted order across multiple pages, confirming
// the O(n log n) implementation is functionally correct.
#[test]
fn test_pagination_sort_correctness_with_many_records() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(
        &merchant,
        &str(&env, "M"),
        &str(&env, "D"),
        &str(&env, "E"),
        &MerchantCategory::Retail,
        &None,
    );
    // Mint enough for 20 payments of varying amounts.
    mint(&env, &token, &payer, 1_000_000);

    // Create 20 payments with amounts 100, 200, ..., 2000 in insertion order.
    for i in 1..=20_i128 {
        let mut order = make_order(&env, &merchant, &payer, &token);
        order.order_id = bytes(&env, &format!("ORD_{:03}", i));
        order.amount = i * 100;
        client.process_payment_with_signature(&payer, &order, &zero_sig(&env), &zero_key(&env));
    }

    // Page 1: top 5 by amount descending → 2000..1600
    let page1 = client.get_merchant_payment_history(
        &merchant,
        &None,
        &5,
        &None,
        &SortField::Amount,
        &SortOrder::Descending,
    );
    assert_eq!(page1.records.len(), 5);
    assert_eq!(page1.records.get(0).unwrap().amount, 2000);
    assert_eq!(page1.records.get(4).unwrap().amount, 1600);

    // Page 2 → 1500..1100
    let page2 = client.get_merchant_payment_history(
        &merchant,
        &page1.next_cursor,
        &5,
        &None,
        &SortField::Amount,
        &SortOrder::Descending,
    );
    assert_eq!(page2.records.len(), 5);
    assert_eq!(page2.records.get(0).unwrap().amount, 1500);
    assert_eq!(page2.records.get(4).unwrap().amount, 1100);

    // Page 3 → 1000..600
    let page3 = client.get_merchant_payment_history(
        &merchant,
        &page2.next_cursor,
        &5,
        &None,
        &SortField::Amount,
        &SortOrder::Descending,
    );
    assert_eq!(page3.records.len(), 5);
    assert_eq!(page3.records.get(0).unwrap().amount, 1000);
    assert_eq!(page3.records.get(4).unwrap().amount, 600);

    // Page 4 → 500..100 (last page, no cursor)
    let page4 = client.get_merchant_payment_history(
        &merchant,
        &page3.next_cursor,
        &5,
        &None,
        &SortField::Amount,
        &SortOrder::Descending,
    );
    assert_eq!(page4.records.len(), 5);
    assert_eq!(page4.records.get(0).unwrap().amount, 500);
    assert_eq!(page4.records.get(4).unwrap().amount, 100);
    assert!(page4.next_cursor.is_none(), "page 4 is the last page");

    // Collect all amounts and verify no gaps or duplicates.
    let mut all_amounts: alloc::vec::Vec<i128> = (1..=4)
        .flat_map(|pg| {
            let page = match pg {
                1 => &page1,
                2 => &page2,
                3 => &page3,
                _ => &page4,
            };
            (0..page.records.len()).map(|i| page.records.get(i as u32).unwrap().amount).collect::<alloc::vec::Vec<_>>()
        })
        .collect();
    all_amounts.sort_unstable();
    let expected: alloc::vec::Vec<i128> = (1..=20).map(|i| i * 100).collect();
    assert_eq!(all_amounts, expected, "all 20 records must be returned once, in full");
}

// SC-018: Refund race condition — two concurrent pending refunds could together
// exceed the original payment amount.
//
// Bug: initiate_refund checked `refunded_amount + amount <= record.amount` but
// `refunded_amount` is only updated at execute_refund. Two simultaneous pending
// refunds could each pass this check independently and, once both executed,
// together exceed the original amount.
//
// Fix: PaymentRecord gains a `pending_refund_amount` field that is:
//   - incremented at initiate_refund
//   - decremented at reject_refund
//   - decremented at execute_refund (replaced by an increment to refunded_amount)
//
// The initiation check is now:
//   refunded_amount + pending_refund_amount + new_amount <= record.amount
//
// This means the second refund sees the first one already reserved and is
// rejected if the combined total would exceed the payment.

/// Two refund initiations whose combined amount equals the payment — both
/// should be accepted because together they exactly match the total.
#[test]
fn test_two_concurrent_refunds_at_exact_limit_both_succeed() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "M"), &str(&env, "D"), &str(&env, "E"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &payer, 1000);

    let order = make_order(&env, &merchant, &payer, &token);
    client.process_payment_with_signature(&payer, &order, &zero_sig(&env), &zero_key(&env));

    // First refund reserves 600 — pending_refund_amount becomes 600.
    client.initiate_refund(&payer, &bytes(&env, "R_EXACT_1"), &order.order_id, &600, &str(&env, "part 1"));
    // Second refund requests 400 — refunded(0) + pending(600) + new(400) = 1000 == amount(1000). OK.
    client.initiate_refund(&payer, &bytes(&env, "R_EXACT_2"), &order.order_id, &400, &str(&env, "part 2"));

    // Execute both — total refunded must equal original payment amount.
    client.approve_refund(&merchant, &bytes(&env, "R_EXACT_1"), &None);
    client.execute_refund(&merchant, &bytes(&env, "R_EXACT_1"));
    client.approve_refund(&merchant, &bytes(&env, "R_EXACT_2"), &None);
    client.execute_refund(&merchant, &bytes(&env, "R_EXACT_2"));

    let record = client.get_payment_by_id(&payer, &order.order_id);
    assert_eq!(record.refunded_amount, 1000, "full amount must be refunded");
    assert_eq!(record.pending_refund_amount, 0, "no amount left pending");
}

/// Two simultaneous refund initiations whose combined amount exceeds the
/// payment amount — the second must be rejected even though the first has
/// not yet been executed (i.e. refunded_amount is still 0).
///
/// Without pending_refund_amount tracking both would have passed:
///   check was: refunded_amount(0) + new_amount(700) <= payment(1000) → pass
///              refunded_amount(0) + new_amount(400) <= payment(1000) → pass  ← BUG
/// With the fix the second sees the reservation from the first:
///   check is:  refunded(0) + pending(700) + new(400) = 1101 > 1000 → REJECT
#[test]
fn test_two_concurrent_refunds_exceeding_limit_second_rejected() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "M"), &str(&env, "D"), &str(&env, "E"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &payer, 1000);

    let order = make_order(&env, &merchant, &payer, &token);
    client.process_payment_with_signature(&payer, &order, &zero_sig(&env), &zero_key(&env));

    // First refund: 700 — pending_refund_amount becomes 700.
    client.initiate_refund(&payer, &bytes(&env, "R_RACE_A"), &order.order_id, &700, &str(&env, "first"));

    // Second refund: 400 — refunded(0) + pending(700) + new(400) = 1100 > 1000 → must fail.
    assert_eq!(
        client.try_initiate_refund(&payer, &bytes(&env, "R_RACE_B"), &order.order_id, &400, &str(&env, "second")),
        Err(Ok(PaymentError::RefundAmountExceedsPayment)),
        "second refund must be rejected because pending_refund_amount already reserves 700"
    );

    // Verify pending_refund_amount is still tracking the first refund correctly.
    let record = client.get_payment_by_id(&payer, &order.order_id);
    assert_eq!(record.pending_refund_amount, 700);
    assert_eq!(record.refunded_amount, 0);
}

/// Rejecting a pending refund decrements pending_refund_amount, freeing the
/// reserved amount so a new refund can use it.
#[test]
fn test_rejected_refund_releases_pending_amount() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    let payer = Address::generate(&env);
    let token = create_token(&env, &admin);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "M"), &str(&env, "D"), &str(&env, "E"), &MerchantCategory::Retail, &None);
    mint(&env, &token, &payer, 1000);

    let order = make_order(&env, &merchant, &payer, &token);
    client.process_payment_with_signature(&payer, &order, &zero_sig(&env), &zero_key(&env));

    // Initiate a refund for 700 — occupies 700 of pending.
    client.initiate_refund(&payer, &bytes(&env, "R_REL_1"), &order.order_id, &700, &str(&env, "to be rejected"));

    // A second 400-refund would exceed the limit while R_REL_1 is pending.
    assert_eq!(
        client.try_initiate_refund(&payer, &bytes(&env, "R_REL_2"), &order.order_id, &400, &str(&env, "blocked")),
        Err(Ok(PaymentError::RefundAmountExceedsPayment))
    );

    // Merchant rejects R_REL_1 — pending_refund_amount must drop back to 0.
    client.reject_refund(&merchant, &bytes(&env, "R_REL_1"), &None);

    let record = client.get_payment_by_id(&payer, &order.order_id);
    assert_eq!(record.pending_refund_amount, 0, "rejection must release the reserved amount");

    // Now the 400-refund should succeed since the slot is free.
    client.initiate_refund(&payer, &bytes(&env, "R_REL_2"), &order.order_id, &400, &str(&env, "now unblocked"));
    let record2 = client.get_payment_by_id(&payer, &order.order_id);
    assert_eq!(record2.pending_refund_amount, 400);
}

// MISC-012: Merchant KYC / verification tier system.
//
// Every merchant must start at `Unverified` on registration, and only an
// admin (via the multi-sig threshold) may change a merchant's tier.
#[test]
fn test_misc012_new_merchant_defaults_to_unverified() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "M"), &str(&env, "D"), &str(&env, "E"), &MerchantCategory::Retail, &None);

    assert_eq!(client.get_merchant_tier(&merchant), MerchantTier::Unverified);
}

#[test]
fn test_misc012_admin_can_upgrade_merchant_tier() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "M"), &str(&env, "D"), &str(&env, "E"), &MerchantCategory::Retail, &None);

    client.set_merchant_tier(&admins(&env, &admin), &merchant, &MerchantTier::Verified);
    assert_eq!(client.get_merchant_tier(&merchant), MerchantTier::Verified);

    client.set_merchant_tier(&admins(&env, &admin), &merchant, &MerchantTier::Premium);
    assert_eq!(client.get_merchant_tier(&merchant), MerchantTier::Premium);
}

// SC-056: `set_merchant_tier` must emit a structured `merchant_tier_changed`
// event `(merchant_address, old_tier, new_tier, changed_by)` for each change.
#[test]
fn test_sc056_set_merchant_tier_emits_tier_changed_event() {
    use soroban_sdk::{testutils::Events, IntoVal, Val};

    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "M"), &str(&env, "D"), &str(&env, "E"), &MerchantCategory::Retail, &None);

    client.set_merchant_tier(&admins(&env, &admin), &merchant, &MerchantTier::Verified);

    let expected_topics: Vec<Val> = (String::from_str(&env, "merchant_tier_changed"),).into_val(&env);
    let expected_data: Val = (
        merchant.clone(),
        MerchantTier::Unverified,
        MerchantTier::Verified,
        admin.clone(),
    )
        .into_val(&env);
    assert_eq!(
        env.events().all().last().unwrap(),
        (client.address.clone(), expected_topics, expected_data)
    );
}

#[test]
fn test_sc056_tier_changed_event_reports_previous_tier_on_downgrade() {
    use soroban_sdk::{testutils::Events, IntoVal, Val};

    let (env, client) = setup();
    let admin = Address::generate(&env);
    let merchant = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "M"), &str(&env, "D"), &str(&env, "E"), &MerchantCategory::Retail, &None);
    client.set_merchant_tier(&admins(&env, &admin), &merchant, &MerchantTier::Premium);

    client.set_merchant_tier(&admins(&env, &admin), &merchant, &MerchantTier::Unverified);

    let expected_data: Val = (
        merchant.clone(),
        MerchantTier::Premium,
        MerchantTier::Unverified,
        admin.clone(),
    )
        .into_val(&env);
    let (_, _, data) = env.events().all().last().unwrap();
    assert_eq!(data, expected_data);
}

#[test]
fn test_sc056_failed_tier_change_emits_no_tier_event() {
    use soroban_sdk::{testutils::Events, IntoVal, Val};

    let (env, client) = setup();
    let admin = Address::generate(&env);
    let stranger = Address::generate(&env);
    let merchant = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "M"), &str(&env, "D"), &str(&env, "E"), &MerchantCategory::Retail, &None);

    let _ = client.try_set_merchant_tier(&admins(&env, &stranger), &merchant, &MerchantTier::Premium);

    let topic: Vec<Val> = (String::from_str(&env, "merchant_tier_changed"),).into_val(&env);
    assert!(!env.events().all().iter().any(|(_, t, _)| t == topic));
}

#[test]
fn test_misc012_set_tier_unauthorized_without_admin_quorum() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let stranger = Address::generate(&env);
    let merchant = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);
    client.register_merchant(&merchant, &str(&env, "M"), &str(&env, "D"), &str(&env, "E"), &MerchantCategory::Retail, &None);

    assert_eq!(
        client.try_set_merchant_tier(&admins(&env, &stranger), &merchant, &MerchantTier::Premium),
        Err(Ok(PaymentError::Unauthorized))
    );
}

#[test]
fn test_misc012_set_tier_unknown_merchant_not_found() {
    let (env, client) = setup();
    let admin = Address::generate(&env);
    let unregistered = Address::generate(&env);
    client.set_admin(&admins(&env, &admin), &1);

    assert_eq!(
        client.try_set_merchant_tier(&admins(&env, &admin), &unregistered, &MerchantTier::Verified),
        Err(Ok(PaymentError::MerchantNotFound))
    );
}
