use crate::{AzureRepositoryScope, AzureSourceIdentity, Result, SourceConnector, TriggerEvent};
use anyhow::{ensure, Context};
use serde_json::{json, Value};

pub fn parse_repository(repository: &Value, scope: &AzureRepositoryScope) -> Result<()> {
    ensure!(
        repository["id"]
            .as_str()
            .is_some_and(|id| id.eq_ignore_ascii_case(&scope.repository_id))
            && repository["project"]["id"]
                .as_str()
                .is_some_and(|id| id.eq_ignore_ascii_case(&scope.project_id))
            && repository["isDisabled"].as_bool() != Some(true)
            && repository["name"]
                .as_str()
                .is_some_and(|name| !name.trim().is_empty())
            && repository["project"]["name"]
                .as_str()
                .is_some_and(|name| !name.trim().is_empty()),
        "Azure repository identity mismatch"
    );
    Ok(())
}

pub fn parse_pr(pr: &Value, scope: &AzureRepositoryScope, number: u64) -> Result<()> {
    ensure!(
        number > 0 && number <= i32::MAX as u64 && pr["pullRequestId"].as_u64() == Some(number),
        "Azure PR number mismatch"
    );
    parse_repository(&pr["repository"], scope)?;
    ensure!(
        matches!(
            pr["status"].as_str(),
            Some("active" | "completed" | "abandoned")
        ),
        "Invalid Azure PR status"
    );
    Ok(())
}

pub fn eligible(pr: &Value, actor: &str) -> Result<bool> {
    match pr["status"].as_str() {
        Some("active") => {}
        Some("completed" | "abandoned") => return Ok(false),
        _ => anyhow::bail!("Invalid Azure PR status"),
    }
    let reviewers = pr["reviewers"]
        .as_array()
        .context("Invalid Azure PR reviewers")?;
    let mut eligible = false;
    for reviewer in reviewers {
        let id = reviewer["id"]
            .as_str()
            .context("Invalid Azure reviewer identity")?;
        let vote = reviewer["vote"]
            .as_i64()
            .context("Invalid Azure reviewer vote")?;
        ensure!(
            matches!(vote, -10 | -5 | 0 | 5 | 10),
            "Invalid Azure reviewer vote"
        );
        if id.eq_ignore_ascii_case(actor)
            && vote <= 0
            && reviewer["isContainer"].as_bool() != Some(true)
            && reviewer["hasDeclined"].as_bool() != Some(true)
        {
            eligible = true;
        }
    }
    Ok(eligible)
}

pub fn validate_ref(reference: &str) -> Result<()> {
    ensure!(
        reference
            .strip_prefix("refs/heads/")
            .is_some_and(|branch| !branch.is_empty())
            && !reference.contains("..")
            && !reference.contains("@{")
            && !reference.ends_with('.')
            && !reference
                .chars()
                .any(|c| c.is_control() || c.is_whitespace() || "~^:?*[\\".contains(c))
            && reference.split('/').all(|segment| !segment.is_empty()
                && !segment.starts_with('.')
                && !segment.ends_with(".lock")),
        "Invalid Azure branch reference"
    );
    Ok(())
}

#[derive(Debug)]
pub(crate) struct AzureForkOutOfScope;
impl std::fmt::Display for AzureForkOutOfScope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Azure fork repository is outside configured scope")
    }
}
impl std::error::Error for AzureForkOutOfScope {}

pub fn source_scope_and_ref(
    source: &SourceConnector,
    scope: &AzureRepositoryScope,
    pr: &Value,
) -> Result<(AzureRepositoryScope, String)> {
    let reference = pr["sourceRefName"]
        .as_str()
        .context("Missing Azure source ref")?;
    validate_ref(reference)?;
    let source_scope = if pr["forkSource"].is_null() {
        scope.clone()
    } else {
        let fork = &pr["forkSource"];
        ensure!(
            fork["name"].as_str() == Some(reference),
            "Azure fork ref mismatch"
        );
        AzureRepositoryScope {
            project_id: crate::azure_uuid(
                fork["repository"]["project"]["id"]
                    .as_str()
                    .context("Missing Azure fork project")?,
            )?,
            repository_id: crate::azure_uuid(
                fork["repository"]["id"]
                    .as_str()
                    .context("Missing Azure fork repository")?,
            )?,
        }
    };
    if !source
        .azure_devops
        .as_ref()
        .is_some_and(|config| config.repositories.contains(&source_scope))
    {
        return Err(AzureForkOutOfScope.into());
    }
    Ok((source_scope, reference.into()))
}

pub fn candidate(
    source: &SourceConnector,
    scope: &AzureRepositoryScope,
    repository: &Value,
    pr: &Value,
    head_sha: &str,
) -> Result<Option<TriggerEvent>> {
    parse_repository(repository, scope)?;
    let number = pr["pullRequestId"]
        .as_u64()
        .context("Missing Azure PR number")?;
    parse_pr(pr, scope, number)?;
    if !eligible(pr, &source.account)? {
        return Ok(None);
    }
    source_scope_and_ref(source, scope, pr)?;
    validate_ref(
        pr["targetRefName"]
            .as_str()
            .context("Missing Azure target ref")?,
    )?;
    ensure!(
        head_sha.len() == 40 && head_sha.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid Azure PR head"
    );
    let config = source
        .azure_devops
        .as_ref()
        .context("Missing Azure configuration")?;
    let identity = AzureSourceIdentity {
        organization: config.organization.clone(),
        project_id: scope.project_id.clone(),
        repository_id: scope.repository_id.clone(),
        project_name: repository["project"]["name"].as_str().unwrap().into(),
        repository_name: repository["name"].as_str().unwrap().into(),
        actor_id: source.account.clone(),
    };
    Ok(Some(TriggerEvent {
        event_id: identity.review_event_id(number, head_sha),
        trigger_id: "pr_review".into(),
        repository: identity.repository_key(),
        number,
        title: pr["title"]
            .as_str()
            .context("Missing Azure PR title")?
            .into(),
        body: pr["description"].as_str().unwrap_or_default().into(),
        actor: source.account.clone(),
        origin_token_profile_id: Some(source.id.clone()),
        url: identity.web_url(number, "pr_review")?,
        head_sha: head_sha.to_ascii_lowercase(),
        payload: json!({"provider":"azure_devops","pull_request":{"pullRequestId":number,"createdBy":{"id":pr["createdBy"]["id"]}}}),
        azure_devops: Some(identity),
    }))
}

use super::AzureReadRequest;
use crate::context::factory::domain::entities::pull_request_review::{
    ReviewHeadChanged, ReviewPullRequestClosed,
};
use crate::{AzureReviewSnapshot, Factory};

pub(crate) struct ReviewContext {
    pub snapshot: AzureReviewSnapshot,
    pub source_scope: AzureRepositoryScope,
    pub source_url: String,
    pub target_url: String,
}

pub(crate) fn ensure_credential_free(factory: &Factory, values: &[&str]) -> Result<()> {
    ensure!(
        values.iter().all(|value| factory.redact(value) == *value),
        "Azure resource identity contains a configured credential"
    );
    Ok(())
}

pub(crate) fn clone_url(factory: &Factory, org: &str, repository: &Value) -> Result<String> {
    let identity = AzureSourceIdentity {
        organization: org.into(),
        project_id: String::new(),
        repository_id: String::new(),
        project_name: repository["project"]["name"]
            .as_str()
            .context("Missing Azure project name")?
            .into(),
        repository_name: repository["name"]
            .as_str()
            .context("Missing Azure repository name")?
            .into(),
        actor_id: String::new(),
    };
    ensure_credential_free(
        factory,
        &[org, &identity.project_name, &identity.repository_name],
    )?;
    let mut url = reqwest::Url::parse(&identity.web_url(1, "pr_review")?)?;
    url.path_segments_mut()
        .map_err(|_| anyhow::anyhow!("Invalid Azure clone URL"))?
        .pop()
        .pop();
    ensure_credential_free(factory, &[url.as_str()])?;
    Ok(url.into())
}

// Resolve the authorized UUID immediately before authenticated Git. Reject a
// changed name instead of reusing a URL that may now belong to another repo.
pub(crate) async fn verify_git_destination(
    factory: &Factory,
    client: &super::AzureDevOps,
    scope: &AzureRepositoryScope,
    expected: &str,
) -> Result<Value> {
    let repository = client
        .read(&AzureReadRequest::Repository(scope.clone()))
        .await?
        .body;
    parse_repository(&repository, scope)?;
    ensure!(
        clone_url(factory, client.organization(), &repository)? == expected,
        "Azure Git destination changed"
    );
    Ok(repository)
}

pub(crate) async fn current_with_client(
    factory: &Factory,
    event: &TriggerEvent,
    client: &super::AzureDevOps,
) -> Result<ReviewContext> {
    client
        .read_fresh(&AzureReadRequest::Actor, |_| {
            current_after_actor(factory, event, client)
        })
        .await
}

async fn current_after_actor(
    factory: &Factory,
    event: &TriggerEvent,
    client: &super::AzureDevOps,
) -> Result<ReviewContext> {
    let settings = factory.store.public_settings()?;
    let source = settings.source_for_event(event)?;
    let identity = event
        .azure_devops
        .as_ref()
        .context("Missing Azure identity")?;
    let scope = identity.scope();
    let target = client
        .read(&AzureReadRequest::Repository(scope.clone()))
        .await?
        .body;
    parse_repository(&target, &scope)?;
    let pr = client
        .read(&AzureReadRequest::Pr(scope.clone(), event.number))
        .await?
        .body;
    parse_pr(&pr, &scope, event.number)?;
    if !eligible(&pr, &source.account)? {
        return Err(ReviewPullRequestClosed.into());
    }
    let (source_scope, source_ref) = source_scope_and_ref(source, &scope, &pr)?;
    let origin = if source_scope == scope {
        target.clone()
    } else {
        let repository = client
            .read(&AzureReadRequest::Repository(source_scope.clone()))
            .await?
            .body;
        parse_repository(&repository, &source_scope)?;
        repository
    };
    let source_url = clone_url(factory, &identity.organization, &origin)?;
    let target_url = clone_url(factory, &identity.organization, &target)?;
    let target_ref = pr["targetRefName"]
        .as_str()
        .context("Missing Azure target ref")?;
    validate_ref(target_ref)?;
    ensure_credential_free(
        factory,
        &[
            &source_ref,
            target_ref,
            &source_scope.project_id,
            &source_scope.repository_id,
            &event.repository,
            &event.actor,
        ],
    )?;
    let head_sha = client.ref_sha(&source_scope, &source_ref).await?;
    if !head_sha.eq_ignore_ascii_case(&event.head_sha) {
        return Err(ReviewHeadChanged.into());
    }
    let base_sha = client.ref_sha(&scope, target_ref).await?;
    let source_repository = format!(
        "azure.devops.{}/{}.{}",
        identity.organization, source_scope.project_id, source_scope.repository_id
    );
    ensure_credential_free(
        factory,
        &[
            &head_sha,
            &base_sha,
            &source_repository,
            &identity.repository_key(),
        ],
    )?;
    factory.store.public_settings()?.source_for_event(event)?;
    Ok(ReviewContext {
        snapshot: AzureReviewSnapshot {
            head_sha,
            base_sha,
            source_repository,
            source_ref,
            target_repository: identity.repository_key(),
            target_ref: target_ref.into(),
        },
        source_scope,
        source_url,
        target_url,
    })
}

pub(crate) async fn check_snapshot(
    factory: &Factory,
    event: &TriggerEvent,
    run: &str,
) -> Result<AzureReviewSnapshot> {
    let settings = factory.store.public_settings()?;
    let client = factory.azure(settings.source_for_event(event)?).await?;
    check_snapshot_with_client(factory, event, run, &client).await
}

pub(crate) async fn check_snapshot_with_client(
    factory: &Factory,
    event: &TriggerEvent,
    run: &str,
    client: &super::AzureDevOps,
) -> Result<AzureReviewSnapshot> {
    let snapshot: AzureReviewSnapshot = serde_json::from_value(
        factory
            .store
            .observation(&format!("azure-review-snapshot:{run}"))?
            .context("Missing Azure review snapshot")?,
    )?;
    let current = current_with_client(factory, event, client).await?;
    ensure!(
        current.snapshot == snapshot,
        "Azure review base or refs changed; retry will prepare a new snapshot"
    );
    Ok(snapshot)
}
