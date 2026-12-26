// SPDX-License-Identifier: MIT
use super::*;
use chrono::Utc;

fn order(order_id: &str) -> PaymentOrder {
    PaymentOrder {
        order_id: order_id.into(),
        merchant_address: "MERCHANT_001".into(),
        payer_address: "PAYER_001".into(),
        token_address: "TOKEN_001".into(),
        amount: 500,
        description: "Test payment".into(),
        expires_at: None,
    }
}

#[test]
fn validate_amount_accepts_positive_value() {
    assert!(validate_amount(100).is_ok());
}

#[test]
fn validate_amount_rejects_zero_or_negative() {
    assert!(validate_amount(0).is_err());
    assert!(validate_amount(-1).is_err());
}

#[test]
fn validate_order_id_rejects_empty_and_long_values() {
    assert!(validate_order_id("",).is_err());
    assert!(validate_order_id(&"a".repeat(65)).is_err());
}

#[test]
fn create_payment_returns_completed_record() {
    let order = PaymentOrder {
        order_id: "ORDER_001".into(),
        merchant_address: "MERCHANT_001".into(),
        payer_address: "PAYER_001".into(),
        token_address: "TOKEN_001".into(),
        amount: 500,
        description: "Test payment".into(),
        expires_at: Some(Utc::now()),
    };

    let record = create_payment(order.clone(), "signature".into()).unwrap();

    assert_eq!(record.order_id, order.order_id);
    assert_eq!(record.amount, order.amount);
    assert_eq!(record.status, PaymentStatus::Completed);
    assert!(record.completed_at.is_some());
}

#[test]
fn same_key_with_different_order_id_is_a_conflict() {
    let mut service = PaymentService::new();
    service
        .submit_payment("KEY_1".into(), order("ORDER_001"), "sig".into())
        .unwrap();

    let result = service.submit_payment("KEY_1".into(), order("ORDER_002"), "sig".into());

    assert!(matches!(
        result,
        Err(PaymentServiceError::IdempotencyConflict)
    ));
    assert!(service.get_payment("ORDER_002").is_none());
}

#[test]
fn same_key_and_order_id_returns_existing_record() {
    let mut service = PaymentService::new();
    let first = service
        .submit_payment("KEY_1".into(), order("ORDER_001"), "sig".into())
        .unwrap()
        .clone();
    let events = service.get_events().len();

    let second = service
        .submit_payment("KEY_1".into(), order("ORDER_001"), "sig".into())
        .unwrap()
        .clone();

    assert_eq!(first, second);
    // The retry must not process the payment again.
    assert_eq!(service.get_events().len(), events);
}

#[test]
fn different_key_with_existing_order_id_is_a_duplicate() {
    let mut service = PaymentService::new();
    service
        .submit_payment("KEY_1".into(), order("ORDER_001"), "sig".into())
        .unwrap();

    let result = service.submit_payment("KEY_2".into(), order("ORDER_001"), "sig".into());

    assert!(matches!(result, Err(PaymentServiceError::DuplicatePayment)));
}
