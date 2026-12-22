use super::{boards, review, AzureDevOps, AzureHttpStatus};
use crate::context::factory::infrastructure::{
    processes::{agents::git_output, azure_git::AzureGitDirectory},
    repositories::azure_issue_publication::{
        AzureIssuePublication, AzureIssuePublicationState as State,
    },
};
use crate::{AzureIssueWorkspace, Factory, Result, TriggerEvent};
use anyhow::{ensure, Context};
use reqwest::Method;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

impl AzureDevOps {
    pub(crate) async fn publish_work_item(
        &self,
        factory: &Factory,
        event: &TriggerEvent,
        run: &str,
        node: &str,
        workspace: &Path,
        result: &Value,
    ) -> Result<()> {
        ensure!(
            result["status"] == "succeeded",
            "Azure publication requires successful node"
        );
        let data = &result["data"];
        ensure!(
            [
                "review",
                "comment",
                "merge",
                "update_pr",
                "release",
                "bump_version"
            ]
            .iter()
            .all(|key| data[*key].is_null()),
            "Unsupported combined Azure Work Item action"
        );
        let title = factory.redact(
            data["publish"]["title"]
                .as_str()
                .context("Missing Azure PR title")?,
        );
        let description = factory.redact(
            data["publish"]["body"]
                .as_str()
                .context("Missing Azure PR body")?,
        );
        ensure!(
            !title.trim().is_empty()
                && !description.trim().is_empty()
                && !description
                    .lines()
                    .any(|line| line.starts_with("AI Factory work item:")),
            "Invalid Azure PR publication text"
        );
        let identity = event
            .azure_devops
            .as_ref()
            .context("Missing Azure identity")?;
        let (repository, _) = boards::current_with_client(factory, event, self, true).await?;
        let snapshot: AzureIssueWorkspace = serde_json::from_value(
            factory
                .store
                .observation(&format!("azure-issue-workspace:{run}"))?
                .context("Missing Azure Work Item workspace")?,
        )?;
        review::ensure_credential_free(
            factory,
            &[
                &snapshot.repository,
                &snapshot.base_ref,
                &snapshot.base_sha,
                &snapshot.branch,
            ],
        )?;
        ensure!(
            repository["defaultBranch"].as_str() == Some(&snapshot.base_ref)
                && snapshot.repository == event.repository,
            "Azure default branch changed"
        );
        ensure!(
            git_output(
                factory,
                workspace,
                &["status", "--porcelain", "--untracked-files=all"],
                None
            )
            .await?
            .is_empty(),
            "Azure publication requires a clean working tree"
        );
        ensure!(
            git_output(factory, workspace, &["branch", "--show-current"], None).await?
                == snapshot.branch,
            "Azure publication branch changed"
        );
        let head = git_output(factory, workspace, &["rev-parse", "HEAD"], None).await?;
        ensure!(
            head.len() == 40
                && head.bytes().all(|b| b.is_ascii_hexdigit())
                && head != snapshot.base_sha,
            "Azure publication has no new commit"
        );
        git_output(
            factory,
            workspace,
            &["merge-base", "--is-ancestor", &snapshot.base_sha, &head],
            None,
        )
        .await?;
        ensure!(
            git_output(
                factory,
                workspace,
                &["rev-parse", &format!("{}^{{tree}}", snapshot.base_sha)],
                None
            )
            .await?
                != git_output(factory, workspace, &["rev-parse", "HEAD^{tree}"], None).await?,
            "Azure publication has no tree changes"
        );
        let guard = AzureGitDirectory::fresh_publication(factory)?;
        review::ensure_credential_free(factory, &[&head])?;
        let bundle_path = guard.bundle_path();
        let bundle_arg = bundle_path.to_str().context("Bundle path is not UTF-8")?;
        let branch = format!("refs/heads/{}", snapshot.branch);
        git_output(
            factory,
            workspace,
            &[
                "bundle",
                "create",
                bundle_arg,
                &branch,
                &format!("^{}", snapshot.base_sha),
            ],
            None,
        )
        .await?;
        let bundle = std::fs::read(&bundle_path)?;
        let marker = format!(
            "AI Factory work item: {:x}",
            Sha256::digest(event.event_id.as_bytes())
        );
        let suffix = format!(
            "\n\nAzure Boards Work Item #{}\n{}\n\n{marker}",
            event.number, event.url
        );
        let description: String = description
            .chars()
            .take(4000usize.saturating_sub(suffix.chars().count()))
            .collect();
        let stage = AzureIssuePublication {
            event_id: event.event_id.clone(),
            identity: identity.clone(),
            work_item_id: event.number,
            source_id: event
                .origin_token_profile_id
                .clone()
                .context("Missing Azure source")?,
            node_id: node.into(),
            flow: Some(factory.store.detail(run)?.flow),
            result: Some(result.clone()),
            workspace: snapshot,
            head_sha: head,
            bundle_sha256: format!("{:x}", Sha256::digest(&bundle)),
            title,
            description: format!("{description}{suffix}"),
            state: State::Staged,
            pr_url: None,
            expected_pr_number: None,
        };
        factory
            .store
            .stage_azure_issue_publication(event, &stage, &bundle)?;
        self.resume_work_item_publication(factory, event).await
    }

    pub(crate) async fn resume_work_item_publication(
        &self,
        factory: &Factory,
        event: &TriggerEvent,
    ) -> Result<()> {
        let mut stage = factory
            .store
            .azure_issue_publication(event)?
            .context("Missing Azure publication stage")?;
        boards::current_with_client(factory, event, self, false).await?;
        let scope = stage.identity.scope();
        let branch = format!("refs/heads/{}", stage.workspace.branch);
        review::ensure_credential_free(
            factory,
            &[
                &branch,
                &stage.workspace.base_ref,
                &stage.workspace.base_sha,
                &stage.head_sha,
                &stage.workspace.repository,
            ],
        )?;
        if stage.state == State::Staged {
            let (latest, _) = boards::current_with_client(factory, event, self, true).await?;
            ensure!(
                latest["defaultBranch"].as_str() == Some(&stage.workspace.base_ref),
                "Azure default branch changed"
            );
            let remote = review::clone_url(factory, &stage.identity.organization, &latest)?;
            let current = self.optional_ref_sha(&scope, &branch).await?;
            if let Some(current) = current {
                ensure!(
                    current == stage.head_sha,
                    "Azure publication branch points to a different commit"
                );
            } else {
                // Always restore the durable bundle to a new private bare repo. The
                // checkout owned by the agent never receives authentication.
                let bare = AzureGitDirectory::fresh_publication(factory)?;
                let bundle = bare.bundle_path();
                std::fs::write(&bundle, factory.store.azure_issue_bundle(event)?)?;
                bare.git(factory, self, &["init", "--bare"], false).await?;
                let (latest, _) = boards::current_with_client(factory, event, self, true).await?;
                ensure!(
                    latest["defaultBranch"].as_str() == Some(&stage.workspace.base_ref)
                        && review::clone_url(factory, &stage.identity.organization, &latest)?
                            == remote,
                    "Azure Git destination changed"
                );
                let destination =
                    review::verify_git_destination(factory, self, &scope, &remote).await?;
                ensure!(
                    destination["defaultBranch"].as_str() == Some(&stage.workspace.base_ref),
                    "Azure default branch changed"
                );
                bare.git_for_event(
                    factory,
                    self,
                    &[
                        "fetch",
                        "--no-tags",
                        "--",
                        &remote,
                        &format!("{}:refs/ai-factory/base", stage.workspace.base_ref),
                    ],
                    true,
                    Some(event),
                )
                .await?;
                bare.git(
                    factory,
                    self,
                    &[
                        "merge-base",
                        "--is-ancestor",
                        &stage.workspace.base_sha,
                        "refs/ai-factory/base",
                    ],
                    false,
                )
                .await?;

                bare.git(
                    factory,
                    self,
                    &[
                        "fetch",
                        "--no-tags",
                        "--",
                        bundle.to_str().context("Invalid bundle path")?,
                        &format!("{branch}:{branch}"),
                    ],
                    false,
                )
                .await?;
                ensure!(
                    bare.git(factory, self, &["rev-parse", &branch], false)
                        .await?
                        == stage.head_sha,
                    "Recovered Azure commit mismatch"
                );
                bare.git(
                    factory,
                    self,
                    &[
                        "merge-base",
                        "--is-ancestor",
                        &stage.workspace.base_sha,
                        &stage.head_sha,
                    ],
                    false,
                )
                .await?;
                ensure!(
                    bare.git(
                        factory,
                        self,
                        &[
                            "rev-parse",
                            &format!("{}^{{tree}}", stage.workspace.base_sha)
                        ],
                        false
                    )
                    .await?
                        != bare
                            .git(
                                factory,
                                self,
                                &["rev-parse", &format!("{}^{{tree}}", stage.head_sha)],
                                false
                            )
                            .await?,
                    "Recovered Azure tree has no changes"
                );
                let (permit, current) = self
                    .acquire_validated(|| async {
                        let (latest, _) =
                            boards::current_with_client(factory, event, self, true).await?;
                        ensure!(
                            latest["defaultBranch"].as_str() == Some(&stage.workspace.base_ref),
                            "Azure default branch changed"
                        );
                        ensure!(
                            review::clone_url(factory, &stage.identity.organization, &latest)?
                                == remote,
                            "Azure Git destination changed"
                        );
                        let current = self.optional_ref_sha(&scope, &branch).await?;
                        let destination =
                            review::verify_git_destination(factory, self, &scope, &remote).await?;
                        ensure!(
                            destination["defaultBranch"].as_str()
                                == Some(&stage.workspace.base_ref),
                            "Azure default branch changed"
                        );
                        Ok(current)
                    })
                    .await?;
                match current {
                    Some(sha) => ensure!(sha == stage.head_sha, "Azure publication branch changed"),
                    None => {
                        let result = bare
                            .git_for_event(
                                factory,
                                self,
                                &[
                                    "push",
                                    "--no-verify",
                                    "--no-recurse-submodules",
                                    "--no-signed",
                                    &format!("--force-with-lease={branch}:"),
                                    "--",
                                    &remote,
                                    &format!("{}:{branch}", stage.head_sha),
                                ],
                                true,
                                Some(event),
                            )
                            .await;
                        // Release the shared gate before checking the push receipt.
                        drop(permit);
                        if self.optional_ref_sha(&scope, &branch).await?.as_deref()
                            != Some(&stage.head_sha)
                        {
                            result?;
                            anyhow::bail!("Azure branch push not confirmed");
                        }
                    }
                }
            }
            stage.state = State::BranchConfirmed;
            factory.store.save_azure_issue_publication(event, &stage)?;
        }
        let mut url = self.url(&[
            &scope.project_id,
            "_apis",
            "git",
            "repositories",
            &scope.repository_id,
            "pullrequests",
        ])?;
        url.query_pairs_mut().append_pair("api-version", "7.1");
        let number = match stage.state {
            State::PrConfirmed { number } | State::Linked { number } => number,
            State::BranchConfirmed | State::PrSending => {
                let mut matching = Vec::new();
                let mut skip = 0;
                loop {
                    self.ensure_credential_free(&branch)?;
                    let mut list_url = url.clone();
                    list_url
                        .query_pairs_mut()
                        .append_pair("searchCriteria.sourceRefName", &branch)
                        .append_pair("searchCriteria.status", "all")
                        .append_pair("$top", "100")
                        .append_pair("$skip", &skip.to_string());
                    let page = self.json_request(Method::GET, list_url, None).await?;
                    let rows = page["value"]
                        .as_array()
                        .context("Invalid Azure collection")?;
                    for pr in rows {
                        if pr["sourceRefName"].as_str().is_none_or(|source| {
                            source == branch || review::validate_ref(source).is_err()
                        }) {
                            // The scoped collection can contain partial rows.
                            // The staged branch alone warrants a pending receipt;
                            // only detail confirmation establishes provenance.
                            let number = pr["pullRequestId"]
                                .as_u64()
                                .filter(|id| *id > 0 && *id <= i32::MAX as u64);
                            Self::remember_pr(factory, event, &stage, number)?;
                            stage.expected_pr_number = stage.expected_pr_number.or(number);
                            stage.state = State::PrSending;
                            matching.push(pr.clone());
                        }
                    }
                    // A candidate remains pending even when this page cannot
                    // establish a complete, trustworthy collection.
                    super::collection_page(&page)?;
                    if rows.is_empty() {
                        break;
                    }
                    ensure!(skip < 100_000, "Azure PR page limit");
                    skip += rows.len();
                }
                ensure!(matching.len() <= 1, "Multiple Azure PRs for staged branch");
                if let Some(pr) = matching.first() {
                    let number = pr["pullRequestId"]
                        .as_u64()
                        .filter(|id| *id > 0 && *id <= i32::MAX as u64)
                        .context("Missing Azure PR number")?;
                    ensure!(
                        stage
                            .expected_pr_number
                            .is_none_or(|expected| expected == number),
                        "Azure PR receipt conflicts with stored identity"
                    );
                    number
                } else {
                    ensure!(
                        stage.state == State::BranchConfirmed,
                        "Azure PR creation remains uncertain"
                    );
                    let (permit, ()) = self
                        .acquire_validated(|| async {
                            let (latest, _) =
                                boards::current_with_client(factory, event, self, true).await?;
                            ensure!(
                                latest["defaultBranch"].as_str() == Some(&stage.workspace.base_ref),
                                "Azure default branch changed"
                            );
                            ensure!(
                                self.optional_ref_sha(&scope, &branch).await?.as_deref()
                                    == Some(&stage.head_sha),
                                "Azure publication branch missing or changed"
                            );
                            Ok(())
                        })
                        .await?;
                    factory.store.public_settings()?.source_for_event(event)?;
                    stage.state = State::PrSending;
                    factory.store.save_azure_issue_publication(event, &stage)?;
                    let payload = json!({"sourceRefName":branch,"targetRefName":stage.workspace.base_ref,"title":stage.title,"description":stage.description,"workItemRefs":[{"id":event.number.to_string()}]});
                    let pr = match self
                        .send_for_event(
                            permit,
                            Method::POST,
                            url.clone(),
                            Some(&payload),
                            Some(event),
                        )
                        .await
                    {
                        Ok(super::AzureRateResponse::Response(response)) => {
                            response.json::<Value>().await?
                        }
                        Ok(super::AzureRateResponse::RateLimited { .. }) => {
                            stage.state = State::BranchConfirmed;
                            factory.store.save_azure_issue_publication(event, &stage)?;
                            return Err(AzureHttpStatus(429).into());
                        }
                        Err(error) => {
                            if super::definitive_rejection(&error) {
                                stage.state = State::BranchConfirmed;
                                factory.store.save_azure_issue_publication(event, &stage)?;
                            }
                            return Err(error);
                        }
                    };
                    let number = pr["pullRequestId"]
                        .as_u64()
                        .filter(|id| *id > 0 && *id <= i32::MAX as u64)
                        .context("Azure PR creation unconfirmed")?;
                    stage.expected_pr_number = Some(number);
                    factory.store.save_azure_issue_publication(event, &stage)?;
                    number
                }
            }
            _ => anyhow::bail!("Invalid Azure publication state"),
        };
        stage.pr_url = Some(self.confirm_pr(factory, event, &stage, number).await?);
        let already_linked = matches!(stage.state, State::Linked { .. });
        if !already_linked {
            stage.state = State::PrConfirmed { number };
            factory.store.save_azure_issue_publication(event, &stage)?;
        }
        let mut links = self.url(&[
            &scope.project_id,
            "_apis",
            "git",
            "repositories",
            &scope.repository_id,
            "pullrequests",
            &number.to_string(),
            "workitems",
        ])?;
        links.query_pairs_mut().append_pair("api-version", "7.1");
        let linked = |items: &[Value]| {
            items.iter().any(|item| {
                item["id"]
                    .as_str()
                    .is_some_and(|id| id == event.number.to_string())
                    || item["id"].as_u64() == Some(event.number)
            })
        };
        if !linked(&self.get_collection(links.clone()).await?) {
            ensure!(
                !already_linked,
                "Previously confirmed Azure Work Item link disappeared"
            );
            // The PR receipt is durable before repairing a missing link.
            for _ in 0..2 {
                let (permit, item) = self
                    .acquire_validated(|| async {
                        let (_, item) =
                            boards::current_with_client(factory, event, self, true).await?;
                        self.confirm_pr(factory, event, &stage, number).await?;
                        Ok(item)
                    })
                    .await?;
                let rev = item["rev"]
                    .as_u64()
                    .context("Missing Azure Work Item revision")?;
                let artifact = format!(
                    "vstfs:///Git/PullRequestId/{}%2F{}%2F{}",
                    scope.project_id, scope.repository_id, number
                );
                if has_artifact_link(&item, &scope, number) {
                    break;
                }
                let mut url = self.url(&[
                    &scope.project_id,
                    "_apis",
                    "wit",
                    "workitems",
                    &event.number.to_string(),
                ])?;
                url.query_pairs_mut().append_pair("api-version", "7.1");
                let patch = json!([{"op":"test","path":"/rev","value":rev},{"op":"add","path":"/relations/-","value":{"rel":"ArtifactLink","url":artifact,"attributes":{"name":"Pull Request"}}}]);
                let result = match self
                    .send_for_event(permit, Method::PATCH, url, Some(&patch), Some(event))
                    .await
                {
                    Ok(super::AzureRateResponse::RateLimited { .. }) => {
                        Err(AzureHttpStatus(429).into())
                    }
                    Ok(super::AzureRateResponse::Response(_)) => Ok(()),
                    Err(error) => Err(error),
                };
                if linked(&self.get_collection(links.clone()).await?) {
                    break;
                }
                if let Err(error) = result {
                    if super::definitive_rejection(&error) {
                        return Err(error);
                    }
                } else {
                    break;
                }
            }
        }
        // Confirm the link and PR within the same uninterrupted validation.
        // A gate wait during either read invalidates earlier observations.
        let request = super::AzureReadRequest::Actor;
        let confirmed_url = self
            .read_fresh(&request, |_| async {
                ensure!(
                    linked(&self.get_collection(links.clone()).await?),
                    "Azure PR created but Work Item link is pending"
                );
                let (_, item) = boards::current_with_client(factory, event, self, false).await?;
                ensure!(
                    has_artifact_link(&item, &scope, number),
                    "Azure PR created but Work Item artifact link is pending"
                );
                let pr = self
                    .read(&super::AzureReadRequest::Pr(stage.identity.scope(), number))
                    .await?;
                self.confirm_pr_after_read(factory, event, &stage, number, pr.body)
                    .await
            })
            .await?;
        stage.pr_url = Some(confirmed_url);
        factory.store.public_settings()?.source_for_event(event)?;
        self.current_token()?;
        stage.state = State::Linked { number };
        factory.store.save_azure_issue_publication(event, &stage)?;
        Ok(())
    }

    async fn confirm_pr(
        &self,
        factory: &Factory,
        event: &TriggerEvent,
        stage: &AzureIssuePublication,
        number: u64,
    ) -> Result<String> {
        let request = super::AzureReadRequest::Pr(stage.identity.scope(), number);
        self.read_fresh(&request, |response| {
            self.confirm_pr_after_read(factory, event, stage, number, response.body)
        })
        .await
    }

    fn validate_pr_identity(
        event: &TriggerEvent,
        stage: &AzureIssuePublication,
        number: u64,
        pr: &Value,
    ) -> Result<()> {
        let scope = stage.identity.scope();
        review::parse_pr(pr, &scope, number)?;
        let branch = format!("refs/heads/{}", stage.workspace.branch);
        let marker = format!(
            "AI Factory work item: {:x}",
            Sha256::digest(event.event_id.as_bytes())
        );
        ensure!(
            pr["forkSource"].is_null()
                && pr["sourceRefName"].as_str() == Some(&branch)
                && pr["targetRefName"].as_str() == Some(&stage.workspace.base_ref)
                && pr["createdBy"]["id"]
                    .as_str()
                    .is_some_and(|id| id.eq_ignore_ascii_case(&event.actor))
                && pr["description"]
                    .as_str()
                    .is_some_and(|description| description.lines().any(|line| line == marker))
                && matches!(pr["status"].as_str(), Some("active" | "completed")),
            "Azure PR provenance mismatch"
        );
        ensure!(
            pr["status"] != "completed"
                || pr["lastMergeSourceCommit"]["commitId"]
                    .as_str()
                    .is_some_and(|sha| sha.eq_ignore_ascii_case(&stage.head_sha)),
            "Azure published PR head mismatch"
        );
        Ok(())
    }

    fn remember_pr(
        factory: &Factory,
        event: &TriggerEvent,
        stage: &AzureIssuePublication,
        number: Option<u64>,
    ) -> Result<()> {
        ensure!(
            stage
                .expected_pr_number
                .zip(number)
                .is_none_or(|(expected, observed)| expected == observed),
            "Azure PR receipt conflicts with stored identity"
        );
        if stage.state == State::BranchConfirmed
            || (stage.state == State::PrSending
                && stage.expected_pr_number.is_none()
                && number.is_some())
        {
            let mut pending = stage.clone();
            pending.state = State::PrSending;
            pending.expected_pr_number = stage.expected_pr_number.or(number);
            factory
                .store
                .save_azure_issue_publication(event, &pending)?;
        }
        Ok(())
    }

    async fn confirm_pr_after_read(
        &self,
        factory: &Factory,
        event: &TriggerEvent,
        stage: &AzureIssuePublication,
        number: u64,
        pr: Value,
    ) -> Result<String> {
        Self::validate_pr_identity(event, stage, number, &pr)?;
        // Retain a compatible identity even if a subsequent validation read fails.
        Self::remember_pr(factory, event, stage, Some(number))?;
        let scope = stage.identity.scope();
        let branch = format!("refs/heads/{}", stage.workspace.branch);
        ensure!(
            pr["status"] == "completed"
                || self.optional_ref_sha(&scope, &branch).await?.as_deref()
                    == Some(&stage.head_sha),
            "Azure published PR head mismatch"
        );
        let repository = self
            .read(&super::AzureReadRequest::Repository(scope.clone()))
            .await?
            .body;
        review::parse_repository(&repository, &scope)?;
        let mut identity = stage.identity.clone();
        identity.project_name = repository["project"]["name"]
            .as_str()
            .context("Missing Azure project name")?
            .into();
        identity.repository_name = repository["name"]
            .as_str()
            .context("Missing Azure repository name")?
            .into();
        self.ensure_credential_free(&identity.project_name)?;
        self.ensure_credential_free(&identity.repository_name)?;
        let url = identity.web_url(number, "pr_review")?;
        self.ensure_credential_free(&url)?;
        Ok(url)
    }
}

fn has_artifact_link(item: &Value, scope: &crate::AzureRepositoryScope, number: u64) -> bool {
    item["relations"].as_array().is_some_and(|relations| {
        relations.iter().any(|relation| {
            relation["rel"] == "ArtifactLink"
                && relation["url"]
                    .as_str()
                    .is_some_and(|url| artifact_matches(url, scope, number))
        })
    })
}

// Azure ArtifactLink encodes the separators as %2F. Compare the three
// identifiers, allowing equivalent hexadecimal escape and UUID casing.
fn artifact_matches(url: &str, scope: &crate::AzureRepositoryScope, number: u64) -> bool {
    let Some(ids) = url.strip_prefix("vstfs:///Git/PullRequestId/") else {
        return false;
    };
    let Ok(decoded) = percent_encoding::percent_decode_str(ids).decode_utf8() else {
        return false;
    };
    let mut parts = decoded.split('/');
    parts
        .next()
        .is_some_and(|id| id.eq_ignore_ascii_case(&scope.project_id))
        && parts
            .next()
            .is_some_and(|id| id.eq_ignore_ascii_case(&scope.repository_id))
        && parts.next() == Some(number.to_string().as_str())
        && parts.next().is_none()
}
