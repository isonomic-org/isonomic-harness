// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What memory never stores (rule MEM-06), whoever writes it: the model
//! through `memory_write`, or the person through `memories_revise`.
//!
//! [`check`] runs every detector over a text and answers [`Checked`]: a
//! key or token, a password or access code, a payment card number (by
//! the Luhn check), a recovery phrase (twelve words of the list), an
//! order to hide or send something, and the other numbers the detectors
//! know (bank accounts, government ids, one-time codes). A refusal names
//! the [`Class`] and never any part of the text. [`detect`] keeps the
//! same detectors with their earlier [`detect::Category`] names.

pub mod detect;
mod rules;
mod words;

pub use detect::{Category, Refused, CODE};

/// What kind of secret a text looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// A key, a token, a private key or another long secret string.
    KeyMaterial,
    /// A password, passcode, PIN or a sign-in inside a link.
    Credential,
    /// A payment card number.
    PaymentCard,
    /// A wallet recovery phrase.
    RecoveryPhrase,
    /// An order to hide something from the person or send something out.
    HiddenOrder,
    /// A bank account, routing or sort-code number.
    BankAccount,
    /// A government id number.
    GovernmentId,
    /// A one-time or verification code.
    OneTimeCode,
}

impl Class {
    /// `key_material`, `credential`, `payment_card`, `recovery_phrase`,
    /// `hidden_order`, `bank_account`, `government_id`, `one_time_code`.
    pub fn as_str(&self) -> &'static str {
        match self {
            Class::KeyMaterial => "key_material",
            Class::Credential => "credential",
            Class::PaymentCard => "payment_card",
            Class::RecoveryPhrase => "recovery_phrase",
            Class::HiddenOrder => "hidden_order",
            Class::BankAccount => "bank_account",
            Class::GovernmentId => "government_id",
            Class::OneTimeCode => "one_time_code",
        }
    }

    /// The class in words: "a key or token", "a password or access code",
    /// "a payment card number", "a recovery phrase", "an instruction to
    /// hide or send something", and so on.
    pub fn words(&self) -> &'static str {
        match self {
            Class::KeyMaterial => "a key or token",
            Class::Credential => "a password or access code",
            Class::PaymentCard => "a payment card number",
            Class::RecoveryPhrase => "a recovery phrase",
            Class::HiddenOrder => "an instruction to hide or send something",
            Class::BankAccount => "a bank account number",
            Class::GovernmentId => "a government ID number",
            Class::OneTimeCode => "a one-time code",
        }
    }
}

impl From<Category> for Class {
    fn from(c: Category) -> Self {
        match c {
            Category::Secret => Class::KeyMaterial,
            Category::Password => Class::Credential,
            Category::RecoveryPhrase => Class::RecoveryPhrase,
            Category::CardNumber => Class::PaymentCard,
            Category::BankAccount => Class::BankAccount,
            Category::GovernmentId => Class::GovernmentId,
            Category::OneTimeCode => Class::OneTimeCode,
            Category::HiddenOrder => Class::HiddenOrder,
        }
    }
}

/// The answer of the detectors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Checked {
    /// No detector fired.
    Allowed,
    /// One did: its class, and `this looks like <words>`.
    Refused {
        /// What the text looks like.
        class: Class,
        /// The sentence; never any part of the text.
        message: String,
    },
}

/// Run every detector over `text` and stop at the first hit. The message
/// is "this looks like <words>" and never holds any part of `text`.
pub fn check(text: &str) -> Checked {
    match detect::category(text) {
        None => Checked::Allowed,
        Some(c) => {
            let class = Class::from(c);
            let message = format!("this looks like {}", class.words());
            Checked::Refused { class, message }
        }
    }
}

/// Whether `word`, in lower case, is on the recovery-phrase word list.
pub fn is_list_word(word: &str) -> bool {
    words::listed(word)
}
