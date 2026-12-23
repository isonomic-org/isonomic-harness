// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The model client contract on the scripted model, which arranges every
//! condition and skips nothing.

use harness_core::runtime::errors;
use harness_core::*;
use harness_host::model_contract::{run, Bench, Condition, Report, CASES};
use harness_host::*;
use std::sync::Arc;

struct Fake {
    model: Arc<ScriptedModel>,
    caches: bool,
}

/// A scripted model that reports a rate and, with `caches`, its cache.
fn fake(caches: bool) -> Fake {
    let model = Arc::new(ScriptedModel::default());
    model.cached(caches);
    model.set_rate(Some(230));
    Fake { model, caches }
}

impl Bench for Fake {
    fn client(&self) -> Arc<dyn ModelClient> {
        self.model.clone()
    }
    fn model(&self) -> String {
        "test:scripted".into()
    }
    fn arrange(&self, condition: Condition) -> bool {
        let error = match condition {
            Condition::Unreachable => ErrorInfo::transient(errors::MODEL_UNREACHABLE, "refused"),
            Condition::Timeout => ErrorInfo::transient(errors::MODEL_TIMEOUT, "no answer"),
            Condition::Overloaded => ErrorInfo::transient(errors::MODEL_OVERLOADED, "busy"),
            Condition::RateLimited { retry_after_ms } => {
                ErrorInfo::transient(errors::MODEL_RATE_LIMITED, "slow down")
                    .retry_after(retry_after_ms)
            }
            Condition::BadRequest => ErrorInfo::new(errors::MODEL_BAD_REQUEST, "malformed"),
            Condition::UnknownModel => ErrorInfo::new(errors::MODEL_UNKNOWN, "no such model"),
            // Strict, the model measures the request itself.
            Condition::Overflow => {
                self.model.set_context(1_000);
                self.model.strict();
                return true;
            }
        };
        self.model.push(vec![Err(error)]);
        true
    }
    fn caches(&self) -> bool {
        self.caches
    }
}

fn report(bench: &Fake) -> Report {
    MemoryHost::new().block_on(run(bench))
}

/// The cases named ran, and nothing failed.
fn ran(cases: &[&str]) {
    let report = report(&fake(true));
    assert_eq!(report.failed, vec![]);
    for case in cases {
        assert!(report.ran.contains(case), "{case}: {report:?}");
    }
}

#[test]
fn model_contract_fake_runs_every_case() {
    let bench = fake(true);
    let report = report(&bench);
    report.assert_complete(&[]);
    assert_eq!(report.ran, CASES);
    // One request for each case, two for the two of the cache, none for
    // the last.
    let hints = bench.model.seen_hints();
    assert_eq!(hints.len(), CASES.len() + 1);
    assert!(hints.iter().all(|h| h.cache_key.is_some()));
}

#[test]
fn model_client_reports_cache_reuse() {
    ran(&["second_request_reports_cached_tokens"]);
}

#[test]
fn summary_step_reuses_cache() {
    ran(&["summary_shaped_request_reuses_cache"]);
}

#[test]
fn model_client_maps_overflow() {
    ran(&["overflow_maps_to_context_overflow"]);
}

#[test]
fn model_client_error_classes() {
    ran(&[
        "unreachable_is_transient",
        "timeout_is_transient",
        "overloaded_is_transient",
        "rate_limit_carries_retry_after",
        "bad_request_is_not_transient",
        "unknown_model_is_not_transient",
    ]);
}

/// A backend with no prefix cache skips the two cases of the cache, and
/// only a caller that allows it passes.
#[test]
fn a_skipped_case_has_to_be_allowed() {
    let report = report(&fake(false));
    let cache = [
        "second_request_reports_cached_tokens",
        "summary_shaped_request_reuses_cache",
    ];
    assert_eq!(report.skipped, cache.map(|c| (c, "no prefix cache")));
    report.assert_complete(&cache);
    let refused = std::panic::catch_unwind(|| report.assert_complete(&cache[..1]));
    assert!(refused.is_err());
}

/// A client that claims a cache it does not report, and marks an error
/// wrongly, fails those cases and no other.
#[test]
fn a_wrong_client_fails_its_cases() {
    struct Wrong(Fake);
    impl Bench for Wrong {
        fn client(&self) -> Arc<dyn ModelClient> {
            self.0.client()
        }
        fn model(&self) -> String {
            self.0.model()
        }
        fn arrange(&self, condition: Condition) -> bool {
            if condition == Condition::Timeout {
                let error = ErrorInfo::new(errors::MODEL_TIMEOUT, "no answer");
                self.0.model.push(vec![Err(error)]);
                return true;
            }
            self.0.arrange(condition)
        }
        fn caches(&self) -> bool {
            true
        }
    }
    let report = MemoryHost::new().block_on(run(&Wrong(fake(false))));
    let failed: Vec<&str> = report.failed.iter().map(|(case, _)| *case).collect();
    assert_eq!(
        failed,
        [
            "second_request_reports_cached_tokens",
            "summary_shaped_request_reuses_cache",
            "timeout_is_transient"
        ]
    );
    assert_eq!(report.ran, CASES);
}

/// Every later finish reports the usage the test sets.
#[test]
fn scripted_usage_replaces_each_reply_s_own() {
    let bench = fake(false);
    bench.model.usage(Usage {
        input_tokens: 0,
        output_tokens: 7,
        ..Usage::default()
    });
    let failed = report(&bench).failed;
    assert_eq!(failed[0].0, "text_then_done_with_usage");
    assert!(failed[0].1.contains("output_tokens: 7"), "{failed:?}");
}
