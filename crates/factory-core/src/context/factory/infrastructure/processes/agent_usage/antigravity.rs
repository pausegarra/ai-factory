use crate::{UsageCode, UsageMetric, UsageMetricKind, UsageObservation, UsageStatus};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;

#[derive(Deserialize)]
struct Group {
    name: String,
    buckets: Vec<Bucket>,
}

#[derive(Deserialize)]
struct Bucket {
    id: String,
    window: String,
    remaining_fraction: Option<f64>,
    reset_time: Option<String>,
    #[serde(default)]
    disabled: bool,
}

pub(super) fn parse(value: &Value) -> Result<UsageObservation, UsageCode> {
    if value["status"] != "SUCCESS" {
        return Err(UsageCode::QueryFailed);
    }
    if value["command"]["name"] != "usage" {
        return Err(UsageCode::Protocol);
    }
    let groups: Vec<Group> = serde_json::from_value(value["command"]["data"]["groups"].clone())
        .map_err(|_| UsageCode::Protocol)?;
    let mut ids = HashSet::new();
    let mut metrics = Vec::new();
    for group in groups {
        for bucket in group.buckets {
            let Some(fraction) = bucket.remaining_fraction.filter(|_| !bucket.disabled) else {
                continue;
            };
            let period = match bucket.window.as_str() {
                "5h" => Some("300 minutes".into()),
                "weekly" => Some("10080 minutes".into()),
                _ => continue,
            };
            let resets_at = bucket
                .reset_time
                .as_deref()
                .map(chrono::DateTime::parse_from_rfc3339)
                .transpose()
                .map_err(|_| UsageCode::Protocol)?
                // agy returns the Unix epoch when a window has no scheduled reset.
                .filter(|date| date.timestamp() != 0)
                .map(|date| date.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true));
            let metric = UsageMetric {
                id: bucket.id,
                label: group.name.clone(),
                kind: UsageMetricKind::Remaining,
                derivation: None,
                value: fraction * 100.0,
                unit: "percent".into(),
                period,
                resets_at,
                limit_reached: Some(fraction == 0.0),
            };
            metric.validate().map_err(|_| UsageCode::Protocol)?;
            if ids.insert(metric.id.clone()) {
                metrics.push(metric);
            }
        }
    }
    if metrics.is_empty() {
        Ok(UsageObservation::state(
            UsageStatus::Unavailable,
            UsageCode::NoQuotaData,
        ))
    } else {
        Ok(UsageObservation::available(metrics))
    }
}
