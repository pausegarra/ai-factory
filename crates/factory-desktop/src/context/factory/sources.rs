use factory_core::{SourceConnector, SourceKind};
use serde_json::Value;

pub(super) fn source_ready(source: &Value) -> bool {
    serde_json::from_value::<SourceConnector>(source.clone()).is_ok_and(|s| {
        s.has_token
            && match s.kind {
                SourceKind::GithubIssues => !s.owners.is_empty(),
                SourceKind::AzureDevOps => s.validate().is_ok(),
            }
    })
}

pub(super) fn source_supports(source: &Value, trigger: &str) -> bool {
    serde_json::from_value::<SourceConnector>(source.clone())
        .is_ok_and(|s| s.supports_trigger(trigger))
}

pub(super) fn source_label(source: &Value, sources: &[Value]) -> String {
    let account = source["account"].as_str().unwrap_or_default();
    let name = source["label"].as_str().filter(|v| !v.is_empty());
    let mut label = if source["type"] == "azure_devops" {
        let org = source["azure_devops"]["organization"]
            .as_str()
            .unwrap_or_default();
        format!("{} ({org} · {account})", name.unwrap_or("Azure DevOps"))
    } else {
        format!("{} (@{account})", name.unwrap_or(account))
    };
    if sources.iter().any(|s| {
        s["id"] != source["id"]
            && s["label"] == source["label"]
            && s["account"] == source["account"]
    }) {
        label.push_str(&format!(" ({})", source["id"].as_str().unwrap_or_default()));
    }
    label
}
