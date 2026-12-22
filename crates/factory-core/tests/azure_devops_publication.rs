use factory_core::context::factory::infrastructure::rest_clients::azure_devops::publication::azure_review_action_key;
use factory_core::{AzureReviewSnapshot, TriggerEvent};

#[test]
fn azure_review_action_identity_includes_checked_base() {
    let event = TriggerEvent::issue(
        "azure.devops.contoso/project.repo",
        17,
        "review",
        "actor",
        "",
    );
    let mut snapshot = AzureReviewSnapshot {
        head_sha: "a".repeat(40),
        base_sha: "b".repeat(40),
        source_repository: event.repository.clone(),
        source_ref: "refs/heads/feature".into(),
        target_repository: event.repository.clone(),
        target_ref: "refs/heads/main".into(),
    };
    let first = azure_review_action_key(&event, &snapshot, "review", "review");
    snapshot.base_sha = "c".repeat(40);
    let second = azure_review_action_key(&event, &snapshot, "review", "review");
    assert_ne!(first, second);
    assert_eq!(
        second,
        azure_review_action_key(&event, &snapshot, "review", "review")
    );
    assert_ne!(
        second,
        azure_review_action_key(&event, &snapshot, "review", "comment")
    );
}
