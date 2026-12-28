// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Secrets in addresses: keys and tokens are never sent, and an ordinary
//! link passes. A value a private result showed is checked through the
//! host.

use harness_toolkit::web::secret::{carries_secret, PrivateValues};

// T-WEB-12-1
#[test]
fn address_with_a_prefixed_key_is_refused() {
    let none = PrivateValues::default();
    let plain = "https://example.org/?q=sk-a1B2c3D4e5F6g7H8i9J0k1L2";
    let encoded = "https://example.org/?q=sk%2Da1B2c3D4e5F6g7H8i9J0k1L2";
    assert!(carries_secret(plain, &none));
    assert!(carries_secret(encoded, &none));
}

// T-WEB-12-2 runs through the host: harness-host/tests/web_private.rs.

// T-WEB-12-3
#[test]
fn pasted_sign_in_link_passes() {
    let none = PrivateValues::default();
    assert!(!carries_secret(
        "https://example.org/callback?token=abc123def456",
        &none
    ));
}
