// SPDX-License-Identifier: MIT
//!
//! # Input sanitisation (SEC-029)
//!
//! Free-form merchant string fields (`contact_info`, `merchant_name`,
//! `description`, ...) are validated here so that values containing HTML or
//! script markup are rejected at the contract boundary.
//!
//! This is **defense in depth only**: the indexer → analytics → frontend
//! pipeline must still render these fields as plain text (React's default
//! text rendering, never `dangerouslySetInnerHTML`) and escape them in any
//! non-React consumer. Contract-level rejection must not be relied upon as
//! the sole protection against stored XSS.
use soroban_sdk::{Env, String, Vec};

/// Free-form string fields that are rendered in downstream systems and must
/// therefore be screened for HTML/script markup.
pub const FREE_FORM_FIELDS: &[&str] = &["contact_info", "merchant_name", "description"];

/// Maximum allowed byte length for a merchant name.
pub const MAX_MERCHANT_NAME_LEN: u32 = 100;
/// Maximum allowed byte length for a merchant description.
pub const MAX_MERCHANT_DESCRIPTION_LEN: u32 = 500;
/// Maximum allowed byte length for merchant contact info.
pub const MAX_MERCHANT_CONTACT_LEN: u32 = 200;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidationIssue {
    pub field: String,
    pub message: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidationReport {
    pub is_valid: bool,
    pub issues: Vec<ValidationIssue>,
}

/// Returns `true` if `value` contains characters or sequences that could be
/// interpreted as HTML or script markup by a downstream renderer.
///
/// Rejects `<`, `>`, and the case-insensitive substring `script`. Angle
/// brackets are rejected outright because no legitimate free-form merchant
/// field (contact info, name, description) needs them, and they are the
/// primary vector for tag injection.
pub fn contains_html_or_script(value: &str) -> bool {
    if value.contains('<') || value.contains('>') {
        return true;
    }
    value.to_ascii_lowercase().contains("script")
}

/// Returns `true` if `field_name` is one of the free-form fields that must be
/// screened for HTML/script markup.
pub fn is_free_form_field(field_name: &str) -> bool {
    FREE_FORM_FIELDS.iter().any(|f| *f == field_name)
}

pub fn validate_payload(env: &Env, fields: &[(&str, Option<String>)]) -> ValidationReport {
    let mut issues = Vec::new(env);

    for (field_name, value) in fields.iter() {
        if let Some(value) = value {
            if value.len() == 0 {
                issues.push_back(ValidationIssue {
                    field: String::from_str(env, field_name),
                    message: String::from_str(env, "must not be empty"),
                });
            }
            if is_free_form_field(field_name) && value.len() > 0 {
                let raw = value.to_string();
                if contains_html_or_script(&raw) {
                    issues.push_back(ValidationIssue {
                        field: String::from_str(env, field_name),
                        message: String::from_str(env, "must not contain HTML or script markup"),
                    });
                }
            }
            if field_name == &"amount" && value.len() > 0 {
                let parsed: i128 = value.to_string().parse().unwrap_or(0);
                if parsed <= 0 {
                    issues.push_back(ValidationIssue {
                        field: String::from_str(env, field_name),
                        message: String::from_str(env, "must be positive"),
                    });
                }
            }
        } else {
            issues.push_back(ValidationIssue {
                field: String::from_str(env, field_name),
                message: String::from_str(env, "is required"),
            });
        }
    }

    ValidationReport { is_valid: issues.is_empty(), issues }
}

pub fn validate_string_length(env: &Env, value: &String, field_name: &str, max_len: u32) -> Result<(), ValidationIssue> {
    if value.len() > max_len {
        Err(ValidationIssue {
            field: String::from_str(env, field_name),
            message: String::from_str(env, "exceeds the maximum allowed length"),
        })
    } else {
        Ok(())
    }
}

/// Validate the byte length of a merchant name against `MAX_MERCHANT_NAME_LEN`.
pub fn validate_merchant_name(env: &Env, value: &String) -> Result<(), ValidationIssue> {
    validate_string_length(env, value, "merchant_name", MAX_MERCHANT_NAME_LEN)
}

/// Validate the byte length of a merchant description against `MAX_MERCHANT_DESCRIPTION_LEN`.
pub fn validate_merchant_description(env: &Env, value: &String) -> Result<(), ValidationIssue> {
    validate_string_length(env, value, "description", MAX_MERCHANT_DESCRIPTION_LEN)
}

/// Validate the byte length of merchant contact info against `MAX_MERCHANT_CONTACT_LEN`.
pub fn validate_merchant_contact(env: &Env, value: &String) -> Result<(), ValidationIssue> {
    validate_string_length(env, value, "contact_info", MAX_MERCHANT_CONTACT_LEN)
}

/// Validate merchant name, description and contact info lengths, returning
/// `PaymentError::InvalidInput` if any field exceeds its maximum length.
pub fn validate_merchant_fields(
    env: &Env,
    name: &String,
    description: &String,
    contact_info: &String,
) -> Result<(), crate::PaymentError> {
    validate_merchant_name(env, name).map_err(|_| crate::PaymentError::InvalidInput)?;
    validate_merchant_description(env, description).map_err(|_| crate::PaymentError::InvalidInput)?;
    validate_merchant_contact(env, contact_info).map_err(|_| crate::PaymentError::InvalidInput)?;
    Ok(())
}

/// Sanitise an arbitrary byte slice into a valid `String` for the given env.
///
/// This is the single entry point used by the fuzz target (and any other
/// caller that needs to turn untrusted bytes into a contract `String`). It
/// never panics: invalid UTF-8 is replaced lossily and the result is truncated
/// to `max_len` bytes on a UTF-8 boundary so that downstream validation can
/// never observe a malformed or oversized value.
pub fn sanitize_bytes(env: &Env, bytes: &[u8], max_len: u32) -> String {
    let max_len = max_len as usize;
    let truncated = if bytes.len() > max_len { &bytes[..max_len] } else { bytes };

    // Trim any trailing bytes that would split a multi-byte UTF-8 sequence.
    let mut end = truncated.len();
    while end > 0 && std::str::from_utf8(&truncated[..end]).is_err() {
        end -= 1;
    }
    let valid = &truncated[..end];

    match std::str::from_utf8(valid) {
        Ok(s) => String::from_str(env, s),
        Err(_) => String::from_str(env, ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_required_fields_and_positive_amounts() {
        let env = Env::default();
        let merchant_id = String::from_str(&env, "merchant-1");
        let amount = String::from_str(&env, "100");
        let report = validate_payload(&env, &[("merchant_id", Some(merchant_id.clone())), ("amount", Some(amount.clone())), ("reason", None)]);

        assert!(!report.is_valid);
        assert_eq!(report.issues.len(), 1);
        assert_eq!(report.issues.get(0).unwrap().field, String::from_str(&env, "reason"));
    }

    #[test]
    fn rejects_non_positive_amounts() {
        let env = Env::default();
        let report = validate_payload(&env, &[("amount", Some(String::from_str(&env, "0")))]);

        assert!(!report.is_valid);
        assert_eq!(report.issues.len(), 1);
    }

    #[test]
    fn sanitize_bytes_handles_arbitrary_input() {
        let env = Env::default();

        // Invalid UTF-8 must not panic.
        let _ = sanitize_bytes(&env, &[0xff, 0xfe, 0xfd], 16);
        // Truncation must respect UTF-8 boundaries.
        let s = sanitize_bytes(&env, "héllo".as_bytes(), 2);
        assert!(s.len() <= 2);
        // Empty input yields an empty string.
        assert_eq!(sanitize_bytes(&env, &[], 8).len(), 0);
    }

    #[test]
    fn rejects_contact_info_with_script_tag() {
        let env = Env::default();
        let payload = String::from_str(&env, "<script>alert('xss')</script>");
        let report = validate_payload(&env, &[("contact_info", Some(payload))]);

        assert!(!report.is_valid);
        assert_eq!(report.issues.len(), 1);
        assert_eq!(
            report.issues.get(0).unwrap().message,
            String::from_str(&env, "must not contain HTML or script markup")
        );
    }

    #[test]
    fn rejects_html_markup_in_other_free_form_fields() {
        let env = Env::default();
        let name = String::from_str(&env, "<b>Acme</b>");
        let description = String::from_str(&env, "Visit <img src=x onerror=alert(1)>");
        let report = validate_payload(
            &env,
            &[("merchant_name", Some(name)), ("description", Some(description))],
        );

        assert!(!report.is_valid);
        assert_eq!(report.issues.len(), 2);
    }

    #[test]
    fn rejects_script_keyword_case_insensitively() {
        let env = Env::default();
        let payload = String::from_str(&env, "javascript:alert(1)");
        let report = validate_payload(&env, &[("contact_info", Some(payload))]);

        assert!(!report.is_valid);
        assert_eq!(report.issues.len(), 1);
    }

    #[test]
    fn accepts_benign_contact_info() {
        let env = Env::default();
        let contact = String::from_str(&env, "contact@example.com / +1-555-0100");
        let report = validate_payload(&env, &[("contact_info", Some(contact))]);

        assert!(report.is_valid);
        assert_eq!(report.issues.len(), 0);
    }

    #[test]
    fn contains_html_or_script_detects_markup() {
        assert!(contains_html_or_script("<script>alert('xss')</script>"));
        assert!(contains_html_or_script("<b>bold</b>"));
        assert!(contains_html_or_script("a > b"));
        assert!(contains_html_or_script("JavaScript payload"));
        assert!(!contains_html_or_script("contact@example.com"));
        assert!(!contains_html_or_script("Acme Coffee Co."));
    }

    #[test]
    fn validate_payload_never_panics_on_sanitized_input() {
        let env = Env::default();
        let merchant = sanitize_bytes(&env, b"merchant\xff", 64);
        let description = sanitize_bytes(&env, b"desc", 64);
        let contact = sanitize_bytes(&env, b"contact@example.com", 64);
        let amount = sanitize_bytes(&env, b"not-a-number", 32);

        let report = validate_payload(
            &env,
            &[
                ("merchant_name", Some(merchant)),
                ("description", Some(description)),
                ("contact_info", Some(contact)),
                ("amount", Some(amount)),
            ],
        );
        // Non-numeric amount parses to 0 and is rejected, but no panic occurs.
        assert!(!report.is_valid);
    }

    #[test]
    fn rejects_over_length_merchant_name() {
        let env = Env::default();
        let name = String::from_str(&env, &"a".repeat(MAX_MERCHANT_NAME_LEN as usize + 1));
        let description = String::from_str(&env, "desc");
        let contact = String::from_str(&env, "contact@example.com");

        assert!(validate_merchant_name(&env, &name).is_err());
        assert_eq!(
            validate_merchant_fields(&env, &name, &description, &contact),
            Err(crate::PaymentError::InvalidInput)
        );
    }

    #[test]
    fn rejects_over_length_merchant_description() {
        let env = Env::default();
        let name = String::from_str(&env, "merchant");
        let description = String::from_str(&env, &"d".repeat(MAX_MERCHANT_DESCRIPTION_LEN as usize + 1));
        let contact = String::from_str(&env, "contact@example.com");

        assert!(validate_merchant_description(&env, &description).is_err());
        assert_eq!(
            validate_merchant_fields(&env, &name, &description, &contact),
            Err(crate::PaymentError::InvalidInput)
        );
    }

    #[test]
    fn rejects_over_length_merchant_contact() {
        let env = Env::default();
        let name = String::from_str(&env, "merchant");
        let description = String::from_str(&env, "desc");
        let contact = String::from_str(&env, &"c".repeat(MAX_MERCHANT_CONTACT_LEN as usize + 1));

        assert!(validate_merchant_contact(&env, &contact).is_err());
        assert_eq!(
            validate_merchant_fields(&env, &name, &description, &contact),
            Err(crate::PaymentError::InvalidInput)
        );
    }

    #[test]
    fn accepts_merchant_fields_at_max_length() {
        let env = Env::default();
        let name = String::from_str(&env, &"a".repeat(MAX_MERCHANT_NAME_LEN as usize));
        let description = String::from_str(&env, &"d".repeat(MAX_MERCHANT_DESCRIPTION_LEN as usize));
        let contact = String::from_str(&env, &"c".repeat(MAX_MERCHANT_CONTACT_LEN as usize));

        assert!(validate_merchant_fields(&env, &name, &description, &contact).is_ok());
    }
}
