use super::{agents::event_branch, azure_git::AzureGitDirectory};
use crate::context::factory::application::dto::pr_workspace::PrWorkspace;
use crate::context::factory::infrastructure::rest_clients::azure_devops::review;
use crate::{Factory, Result, TriggerEvent};
use anyhow::{ensure, Context};
use std::path::Path;

pub(crate) async fn prepare(
    factory: &Factory,
    run: &str,
    event: &TriggerEvent,
    workspace: &Path,
) -> Result<()> {
    let settings = factory.store.public_settings()?;
    let source = settings.source_for_event(event)?;
    let client = factory.azure(source).await?;
    let context = review::current_with_client(factory, event, &client).await?;
    let snapshot = &context.snapshot;
    let branch = event_branch(event);
    review::ensure_credential_free(factory, &[&branch])?;
    let repo = AzureGitDirectory::fresh_preparation(factory, workspace)?;
    let target_scope = event
        .azure_devops
        .as_ref()
        .context("Missing Azure identity")?
        .scope();
    review::verify_git_destination(factory, &client, &target_scope, &context.target_url).await?;
    repo.git_for_event(
        factory,
        &client,
        &[
            "clone",
            "--no-checkout",
            "--no-tags",
            "--no-hardlinks",
            "--",
            &context.target_url,
            ".",
        ],
        true,
        Some(event),
    )
    .await?;
    for (scope, url, reference, target, expected) in [
        (
            &target_scope,
            &context.target_url,
            &snapshot.target_ref,
            "refs/ai-factory/base",
            &snapshot.base_sha,
        ),
        (
            &context.source_scope,
            &context.source_url,
            &snapshot.source_ref,
            "refs/ai-factory/head",
            &snapshot.head_sha,
        ),
    ] {
        review::verify_git_destination(factory, &client, scope, url).await?;
        repo.git_for_event(
            factory,
            &client,
            &[
                "fetch",
                "--no-tags",
                "--",
                url,
                &format!("{reference}:{target}"),
            ],
            true,
            Some(event),
        )
        .await?;
        let actual = repo
            .git(
                factory,
                &client,
                &["rev-parse", "--verify", &format!("{target}^{{commit}}")],
                false,
            )
            .await?;
        if target == "refs/ai-factory/head" && &actual != expected {
            return Err(
                crate::context::factory::domain::entities::pull_request_review::ReviewHeadChanged
                    .into(),
            );
        }
        ensure!(
            &actual == expected,
            "Azure PR refs changed during workspace preparation"
        );
    }
    repo.git(
        factory,
        &client,
        &["checkout", "-b", &branch, &snapshot.head_sha],
        false,
    )
    .await?;
    ensure!(
        review::current_with_client(factory, event, &client)
            .await?
            .snapshot
            == *snapshot,
        "Azure PR refs changed during workspace preparation"
    );
    review::verify_git_destination(factory, &client, &target_scope, &context.target_url).await?;
    review::verify_git_destination(factory, &client, &context.source_scope, &context.source_url)
        .await?;
    let pr_workspace = PrWorkspace {
        repository: event.repository.clone(),
        number: event.number,
        merged: false,
        head_repository: snapshot.source_repository.clone(),
        head_ref: snapshot.source_ref.trim_start_matches("refs/heads/").into(),
        head_sha: snapshot.head_sha.clone(),
        base_ref: snapshot.target_ref.trim_start_matches("refs/heads/").into(),
        base_sha: snapshot.base_sha.clone(),
    };
    factory.store.observe(
        &format!("pr-workspace:{run}"),
        &serde_json::to_value(pr_workspace)?,
    )?;
    factory.store.observe(
        &format!("azure-review-snapshot:{run}"),
        &serde_json::to_value(snapshot)?,
    )?;
    factory.store.observe(
        &format!("identity:{run}"),
        &serde_json::json!({"login":event.actor,"id":event.actor}),
    )?;
    repo.finish_preparation();
    Ok(())
}

pub(crate) async fn prepare_issue(
    factory: &Factory,
    run: &str,
    event: &TriggerEvent,
    workspace: &Path,
) -> Result<()> {
    use crate::context::factory::infrastructure::rest_clients::azure_devops::boards;
    let settings = factory.store.public_settings()?;
    let source = settings.source_for_event(event)?;
    let identity = event
        .azure_devops
        .as_ref()
        .context("Missing Azure identity")?;
    let client = factory.azure(source).await?;
    let (repository, _) = boards::current_with_client(factory, event, &client, true).await?;
    let reference = repository["defaultBranch"]
        .as_str()
        .context("Missing Azure default branch")?;
    review::validate_ref(reference)?;
    let remote = review::clone_url(factory, &identity.organization, &repository)?;
    let branch = event_branch(event);
    review::ensure_credential_free(
        factory,
        &[reference, &branch, &event.repository, &event.actor],
    )?;
    let base = client.ref_sha(&identity.scope(), reference).await?;
    review::ensure_credential_free(factory, &[&base])?;
    let guard = AzureGitDirectory::fresh_preparation(factory, workspace)?;
    let destination =
        review::verify_git_destination(factory, &client, &identity.scope(), &remote).await?;
    ensure!(
        destination["defaultBranch"].as_str() == Some(reference),
        "Azure default branch moved"
    );
    guard
        .git_for_event(
            factory,
            &client,
            &[
                "clone",
                "--no-checkout",
                "--no-tags",
                "--no-hardlinks",
                "--",
                &remote,
                ".",
            ],
            true,
            Some(event),
        )
        .await?;
    let destination =
        review::verify_git_destination(factory, &client, &identity.scope(), &remote).await?;
    ensure!(
        destination["defaultBranch"].as_str() == Some(reference),
        "Azure default branch moved"
    );
    guard
        .git_for_event(
            factory,
            &client,
            &[
                "fetch",
                "--no-tags",
                "--",
                &remote,
                &format!("{reference}:refs/ai-factory/base"),
            ],
            true,
            Some(event),
        )
        .await?;
    ensure!(
        guard
            .git(
                factory,
                &client,
                &["rev-parse", "--verify", "refs/ai-factory/base^{commit}"],
                false
            )
            .await?
            == base,
        "Azure default branch moved"
    );
    guard
        .git(factory, &client, &["checkout", "-b", &branch, &base], false)
        .await?;
    let (current, _) = boards::current_with_client(factory, event, &client, true).await?;
    ensure!(
        current["defaultBranch"].as_str() == Some(reference)
            && client.ref_sha(&identity.scope(), reference).await? == base,
        "Azure default branch moved"
    );
    let destination =
        review::verify_git_destination(factory, &client, &identity.scope(), &remote).await?;
    ensure!(
        destination["defaultBranch"].as_str() == Some(reference),
        "Azure default branch moved"
    );
    let snapshot = crate::AzureIssueWorkspace {
        repository: event.repository.clone(),
        base_ref: reference.into(),
        base_sha: base,
        branch,
    };
    factory.store.observe(
        &format!("azure-issue-workspace:{run}"),
        &serde_json::to_value(snapshot)?,
    )?;
    factory.store.observe(
        &format!("identity:{run}"),
        &serde_json::json!({"login":event.actor,"id":event.actor}),
    )?;
    guard.finish_preparation();
    Ok(())
}
