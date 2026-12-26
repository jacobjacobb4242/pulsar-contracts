// SPDX-License-Identifier: MIT
use soroban_sdk::{Env, String};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResponseMetadata {
    pub timestamp: u64,
    pub version: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PaginationInfo {
    pub limit: u32,
    pub offset: u32,
    pub total: u32,
    pub has_more: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ApiResponse {
    pub success: bool,
    pub status_code: u32,
    pub message: String,
    pub data: Option<String>,
    pub metadata: ResponseMetadata,
    pub pagination: Option<PaginationInfo>,
    pub error_code: Option<String>,
}

pub fn format_success_response(
    env: &Env,
    message: &str,
    data: Option<&str>,
    pagination: Option<PaginationInfo>,
) -> ApiResponse {
    ApiResponse {
        success: true,
        status_code: 200,
        message: String::from_str(env, message),
        data: data.map(|value| String::from_str(env, value)),
        metadata: ResponseMetadata {
            timestamp: 0,
            version: 1,
        },
        pagination,
        error_code: None,
    }
}

pub fn format_error_response(env: &Env, message: &str, status_code: u32) -> ApiResponse {
    ApiResponse {
        success: false,
        status_code,
        message: String::from_str(env, message),
        data: None,
        metadata: ResponseMetadata {
            timestamp: 0,
            version: 1,
        },
        pagination: None,
        error_code: Some(String::from_str(env, "request_failed")),
    }
}

/// Formats an amount for inclusion in a query response.
///
/// Negative amounts should never exist in storage; if one is encountered
/// (e.g. via storage corruption) an explicit error response is returned
/// instead of formatting the value.
pub fn format_amount_response(env: &Env, amount: i128) -> ApiResponse {
    if amount < 0 {
        return format_error_response(env, "invalid amount: negative value", 400);
    }

    let mut buffer = [0u8; 40];
    let mut len = 0usize;
    let mut value = amount;

    if value == 0 {
        buffer[0] = b'0';
        len = 1;
    } else {
        while value > 0 {
            buffer[len] = b'0' + (value % 10) as u8;
            value /= 10;
            len += 1;
        }
        buffer[..len].reverse();
    }

    let amount_str = core::str::from_utf8(&buffer[..len]).unwrap_or("0");
    format_success_response(env, "ok", Some(amount_str), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_success_payload_with_metadata_and_pagination() {
        let env = Env::default();
        let response = format_success_response(
            &env,
            "ok",
            Some("payment-created"),
            Some(PaginationInfo {
                limit: 10,
                offset: 0,
                total: 25,
                has_more: true,
            }),
        );

        assert!(response.success);
        assert_eq!(response.status_code, 200);
        assert!(response.pagination.is_some());
        assert_eq!(response.metadata.version, 1);
    }

    #[test]
    fn formats_error_payload_with_status_code() {
        let env = Env::default();
        let response = format_error_response(&env, "invalid request", 400);

        assert!(!response.success);
        assert_eq!(response.status_code, 400);
        assert!(response.error_code.is_some());
    }

    #[test]
    fn formats_zero_amount() {
        let env = Env::default();
        let response = format_amount_response(&env, 0);

        assert!(response.success);
        assert_eq!(response.status_code, 200);
        assert_eq!(response.data, Some(String::from_str(&env, "0")));
    }

    #[test]
    fn formats_max_i128_amount() {
        let env = Env::default();
        let response = format_amount_response(&env, i128::MAX);

        assert!(response.success);
        assert_eq!(response.status_code, 200);
        assert_eq!(
            response.data,
            Some(String::from_str(&env, "170141183460469231731687303715884105727"))
        );
    }

    #[test]
    fn rejects_negative_amount() {
        let env = Env::default();
        let response = format_amount_response(&env, -1);

        assert!(!response.success);
        assert_eq!(response.status_code, 400);
        assert!(response.data.is_none());
        assert!(response.error_code.is_some());
    }

    #[test]
    fn rejects_min_i128_amount() {
        let env = Env::default();
        let response = format_amount_response(&env, i128::MIN);

        assert!(!response.success);
        assert_eq!(response.status_code, 400);
        assert!(response.data.is_none());
        assert!(response.error_code.is_some());
    }
}
