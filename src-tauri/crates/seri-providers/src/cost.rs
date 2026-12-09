use crate::types::{CostReport, CostStatus, CredentialKind, ModelPricing, TokenUsage};

const TOKENS_PER_MILLION: f64 = 1_000_000.0;

pub fn compute_cost(
    credential: CredentialKind,
    pricing: Option<&ModelPricing>,
    usage: &TokenUsage,
    reported_actual_usd: Option<f64>,
) -> CostReport {
    match credential {
        CredentialKind::Subscription => CostReport {
            amount_usd: None,
            status: CostStatus::Included,
            source: "subscription".to_string(),
        },
        CredentialKind::Local => CostReport {
            amount_usd: Some(0.0),
            status: CostStatus::Local,
            source: "local".to_string(),
        },
        CredentialKind::ApiKey => {
            if let Some(actual_usd) = reported_actual_usd {
                if actual_usd.is_finite() && actual_usd >= 0.0 {
                    return CostReport {
                        amount_usd: Some(actual_usd),
                        status: CostStatus::Actual,
                        source: "provider_cost_api".to_string(),
                    };
                }
                return CostReport {
                    amount_usd: None,
                    status: CostStatus::Unknown,
                    source: "none".to_string(),
                };
            }

            let Some(pricing) = pricing else {
                return CostReport {
                    amount_usd: None,
                    status: CostStatus::Unknown,
                    source: "none".to_string(),
                };
            };

            let cached_tokens = usage
                .cache_read_tokens
                .saturating_add(usage.cache_write_tokens);
            let non_cached_input_tokens = usage.input_tokens.saturating_sub(cached_tokens);
            let cache_read_rate = pricing
                .cache_read_per_million_usd
                .unwrap_or(pricing.input_per_million_usd);
            let cache_write_rate = pricing
                .cache_write_per_million_usd
                .unwrap_or(pricing.input_per_million_usd);

            let input_usd = (non_cached_input_tokens as f64 / TOKENS_PER_MILLION)
                * pricing.input_per_million_usd
                + (usage.cache_read_tokens as f64 / TOKENS_PER_MILLION) * cache_read_rate
                + (usage.cache_write_tokens as f64 / TOKENS_PER_MILLION) * cache_write_rate;
            let output_usd =
                (usage.output_tokens as f64 / TOKENS_PER_MILLION) * pricing.output_per_million_usd;
            let total_usd = input_usd + output_usd;

            if !total_usd.is_finite() || total_usd < 0.0 {
                return CostReport {
                    amount_usd: None,
                    status: CostStatus::Unknown,
                    source: "none".to_string(),
                };
            }

            CostReport {
                amount_usd: Some(total_usd),
                status: CostStatus::Estimated,
                source: "catalog_pricing".to_string(),
            }
        }
    }
}

pub fn aggregate_costs(reports: &[CostReport]) -> CostReport {
    if reports.is_empty() {
        return CostReport {
            amount_usd: None,
            status: CostStatus::Unknown,
            source: "none".to_string(),
        };
    }
    if reports.len() == 1 {
        return reports[0].clone();
    }

    let weakest_status = reports
        .iter()
        .map(|report| report.status)
        .min()
        .unwrap_or(CostStatus::Unknown);

    let first_source = reports[0].source.as_str();
    let source = if reports.iter().all(|r| r.source == first_source) {
        first_source.to_string()
    } else {
        "aggregated".to_string()
    };

    match weakest_status {
        CostStatus::Unknown => CostReport {
            amount_usd: None,
            status: CostStatus::Unknown,
            source,
        },
        CostStatus::Included => CostReport {
            amount_usd: None,
            status: CostStatus::Included,
            source,
        },
        CostStatus::Local => CostReport {
            amount_usd: Some(0.0),
            status: CostStatus::Local,
            source,
        },
        CostStatus::Actual | CostStatus::Estimated => {
            let mut total = 0.0;
            for report in reports {
                match report.status {
                    CostStatus::Actual | CostStatus::Estimated => match report.amount_usd {
                        Some(v) if v.is_finite() && v >= 0.0 => total += v,
                        _ => {
                            return CostReport {
                                amount_usd: None,
                                status: CostStatus::Unknown,
                                source,
                            };
                        }
                    },
                    CostStatus::Local => {
                        if let Some(v) = report.amount_usd {
                            if v.is_finite() && v >= 0.0 {
                                total += v;
                            }
                        }
                    }
                    CostStatus::Included => {}
                    CostStatus::Unknown => unreachable!(),
                }
            }
            CostReport {
                amount_usd: Some(total),
                status: weakest_status,
                source,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx_eq(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-12
    }

    #[test]
    fn subscription_and_local_costs_follow_invariants() {
        let usage = TokenUsage {
            input_tokens: 100_000,
            output_tokens: 10_000,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
        };
        let pricing = ModelPricing {
            input_per_million_usd: 3.0,
            output_per_million_usd: 15.0,
            cache_read_per_million_usd: Some(0.3),
            cache_write_per_million_usd: Some(3.75),
        };

        let sub = compute_cost(CredentialKind::Subscription, Some(&pricing), &usage, None);
        assert_eq!(sub.status, CostStatus::Included);
        assert_eq!(sub.amount_usd, None);
        assert_eq!(sub.source, "subscription");

        let local = compute_cost(CredentialKind::Local, Some(&pricing), &usage, None);
        assert_eq!(local.status, CostStatus::Local);
        assert_eq!(local.amount_usd, Some(0.0));
        assert_eq!(local.source, "local");
    }

    #[test]
    fn openrouter_actual_cost_reports_actual_and_missing_cost_is_unknown_not_zero() {
        let usage = TokenUsage {
            input_tokens: 5_000,
            output_tokens: 1_000,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
        };

        let actual = compute_cost(CredentialKind::ApiKey, None, &usage, Some(0.042));
        assert_eq!(actual.status, CostStatus::Actual);
        assert!(approx_eq(actual.amount_usd.unwrap(), 0.042));
        assert_eq!(actual.source, "provider_cost_api");

        let missing = compute_cost(CredentialKind::ApiKey, None, &usage, None);
        assert_eq!(missing.status, CostStatus::Unknown);
        assert_eq!(missing.amount_usd, None);
        assert_eq!(missing.source, "none");
    }

    #[test]
    fn catalog_pricing_subtracts_cache_tokens_without_double_billing_or_underflow() {
        let pricing = ModelPricing {
            input_per_million_usd: 3.0,
            output_per_million_usd: 15.0,
            cache_read_per_million_usd: Some(0.3),
            cache_write_per_million_usd: Some(3.75),
        };

        // 1,000,000 total input = 200,000 non-cached + 600,000 cache read + 200,000 cache write
        let usage = TokenUsage {
            input_tokens: 1_000_000,
            output_tokens: 100_000,
            cache_read_tokens: 600_000,
            cache_write_tokens: 200_000,
        };
        let report = compute_cost(CredentialKind::ApiKey, Some(&pricing), &usage, None);
        assert_eq!(report.status, CostStatus::Estimated);
        // 0.2*3.0 + 0.6*0.3 + 0.2*3.75 + 0.1*15.0 = 0.60 + 0.18 + 0.75 + 1.50 = 3.03
        assert!(approx_eq(report.amount_usd.unwrap(), 3.03));

        // Cache tokens exceeding input_tokens saturate non-cached input at 0 instead of underflowing.
        let skewed = TokenUsage {
            input_tokens: 100_000,
            output_tokens: 0,
            cache_read_tokens: 500_000,
            cache_write_tokens: 0,
        };
        let skewed_report = compute_cost(CredentialKind::ApiKey, Some(&pricing), &skewed, None);
        assert!(approx_eq(skewed_report.amount_usd.unwrap(), 0.15));
    }

    #[test]
    fn aggregate_costs_downgrades_to_weakest_status_across_turns() {
        let actual = CostReport {
            amount_usd: Some(0.10),
            status: CostStatus::Actual,
            source: "provider_cost_api".to_string(),
        };
        let estimated = CostReport {
            amount_usd: Some(0.25),
            status: CostStatus::Estimated,
            source: "catalog_pricing".to_string(),
        };
        let included = CostReport {
            amount_usd: None,
            status: CostStatus::Included,
            source: "subscription".to_string(),
        };
        let local = CostReport {
            amount_usd: Some(0.0),
            status: CostStatus::Local,
            source: "local".to_string(),
        };
        let unknown = CostReport {
            amount_usd: None,
            status: CostStatus::Unknown,
            source: "none".to_string(),
        };

        assert_eq!(aggregate_costs(&[]).status, CostStatus::Unknown);

        let act_est = aggregate_costs(&[actual.clone(), estimated.clone()]);
        assert_eq!(act_est.status, CostStatus::Estimated);
        assert!(approx_eq(act_est.amount_usd.unwrap(), 0.35));

        let act_local = aggregate_costs(&[actual.clone(), local.clone()]);
        assert_eq!(act_local.status, CostStatus::Actual);
        assert!(approx_eq(act_local.amount_usd.unwrap(), 0.10));

        let act_inc = aggregate_costs(&[actual.clone(), included.clone()]);
        assert_eq!(act_inc.status, CostStatus::Actual);
        assert!(approx_eq(act_inc.amount_usd.unwrap(), 0.10));

        let inc_local = aggregate_costs(&[included.clone(), local.clone()]);
        assert_eq!(inc_local.status, CostStatus::Included);
        assert_eq!(inc_local.amount_usd, None);

        let all_local = aggregate_costs(&[local.clone(), local.clone()]);
        assert_eq!(all_local.status, CostStatus::Local);
        assert_eq!(all_local.amount_usd, Some(0.0));

        let with_unknown = aggregate_costs(&[actual, estimated, unknown]);
        assert_eq!(with_unknown.status, CostStatus::Unknown);
        assert_eq!(with_unknown.amount_usd, None);
    }
}
