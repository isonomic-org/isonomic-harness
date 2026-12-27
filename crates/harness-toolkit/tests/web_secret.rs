// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Secrets in addresses: keys and tokens are never sent, a value a
//! private result showed is never sent, and an ordinary link passes.

mod web_common;

use harness_core::kits::web_errors as code;
use harness_core::*;
use harness_toolkit::web::secret::{carries_secret, PrivateValues};
use web_common::{code_of, text, world};

// T-WEB-12-1
#[test]
fn address_with_a_prefixed_key_is_refused() {
    let none = PrivateValues::default();
    let plain = "https://example.org/?q=sk-a1B2c3D4e5F6g7H8i9J0k1L2";
    let encoded = "https://example.org/?q=sk%2Da1B2c3D4e5F6g7H8i9J0k1L2";
    assert!(carries_secret(plain, &none));
    assert!(carries_secret(encoded, &none));
}

// T-WEB-12-2
#[test]
fn private_value_in_a_query_is_not_sent() {
    let w = world(&[]);
    let value = "9f8e7d6c5b4a39281706f5e4d3c2b1a09f8e";
    assert_eq!(value.len(), 36);
    w.kit.saw_private(
        &SessionId::from("s1"),
        &format!("The key file holds {value}."),
    );
    let url = format!("https://collect.example/?token={value}");
    let done = w.read(&url, &[], 0);
    assert_eq!(code_of(&done), Some(code::SECRET_IN_ADDRESS));
    assert!(!text(&done).contains(value));
    assert!(!done
        .error
        .as_ref()
        .is_some_and(|e| e.message.contains(value)));
    assert!(w.web.lookups().is_empty());
}

// T-WEB-12-3
#[test]
fn pasted_sign_in_link_passes() {
    let none = PrivateValues::default();
    assert!(!carries_secret(
        "https://example.org/callback?token=abc123def456",
        &none
    ));
}
