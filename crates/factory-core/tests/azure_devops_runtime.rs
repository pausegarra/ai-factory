mod common;
use factory_core::{AzureReviewSnapshot, AzureSourceIdentity};

#[test]
fn azure_workspace_snapshot_distinguishes_base_and_source_repository() {
    let identity = AzureSourceIdentity {
        organization: "contoso".into(),
        project_id: "11111111-1111-4111-8111-111111111111".into(),
        repository_id: "22222222-2222-4222-8222-222222222222".into(),
        project_name: "My Project".into(),
        repository_name: "My Repo".into(),
        actor_id: "33333333-3333-4333-8333-333333333333".into(),
    };
    let snapshot = AzureReviewSnapshot {
        head_sha: "a".repeat(40),
        base_sha: "b".repeat(40),
        source_repository: identity.repository_key(),
        source_ref: "refs/heads/feature".into(),
        target_repository: identity.repository_key(),
        target_ref: "refs/heads/main".into(),
    };
    let mut moved = snapshot.clone();
    moved.base_sha = "c".repeat(40);
    assert_ne!(snapshot, moved);
    moved = snapshot.clone();
    moved.source_repository = "azure.devops.contoso/another.repo".into();
    assert_ne!(snapshot, moved);
}

#[cfg(unix)]
mod runtime {
    use factory_core::{Factory, Settings};
    use serde_json::{json, Value};
    use std::{
        os::unix::fs::PermissionsExt,
        sync::{Arc, Mutex},
        time::Duration,
    };

    #[tokio::test]
    async fn azure_review_runtime_posts_thread_for_actual_source_and_target_refs() {
        review_runtime(Scenario::Normal).await;
    }

    #[tokio::test]
    async fn azure_review_retry_real_after_base_moves_during_post_and_restart() {
        review_runtime(Scenario::MovedBase).await;
    }

    #[tokio::test]
    async fn azure_review_final_snapshot_revalidates_head_after_wait() {
        review_runtime(Scenario::FinalHeadDuringWait).await;
    }

    #[tokio::test]
    async fn azure_review_missing_codex_binding_has_neutral_diagnostic() {
        review_runtime(Scenario::MissingCodexBinding).await;
    }

    #[tokio::test]
    async fn azure_review_progress_with_repeated_retry_after() {
        review_runtime(Scenario::RateLimited).await;
    }

    #[tokio::test]
    async fn azure_review_bounds_repeated_rate_validation_and_recovers() {
        review_runtime(Scenario::PersistentRate).await;
    }

    #[tokio::test]
    async fn azure_review_reconciles_lost_thread_response() {
        review_runtime(Scenario::LostResponse).await;
    }

    #[tokio::test]
    async fn azure_review_reconciles_success_without_author() {
        review_runtime(Scenario::MissingReceiptAuthor).await;
    }

    #[tokio::test]
    async fn azure_review_reconciles_success_without_thread_id() {
        review_runtime(Scenario::MissingThreadId).await;
    }

    #[tokio::test]
    async fn azure_review_reconciles_success_without_comment_id() {
        review_runtime(Scenario::MissingCommentId).await;
    }

    #[tokio::test]
    async fn azure_review_rejects_conflicting_success_receipts_and_unverified_list() {
        for scenario in [
            Scenario::ConflictingReceiptAuthor,
            Scenario::ConflictingReceiptBody,
            Scenario::ConflictingPartialId,
            Scenario::IncompleteListedReceipt,
        ] {
            review_runtime(scenario).await;
        }
    }

    #[tokio::test]
    async fn azure_review_partial_receipt_survives_interrupted_reconciliation_and_restart() {
        review_runtime(Scenario::InterruptedPartialId).await;
    }

    #[tokio::test]
    async fn azure_review_get_partial_receipt_survives_restart() {
        review_runtime(Scenario::GetPartialId).await;
    }

    #[tokio::test]
    async fn azure_review_historical_get_partial_receipt_requires_matching_ids() {
        review_runtime(Scenario::HistoricalGetPartialId).await;
    }

    #[tokio::test]
    async fn azure_review_historical_partial_receipt_requires_matching_ids() {
        review_runtime(Scenario::HistoricalPartialId).await;
    }

    #[tokio::test]
    async fn azure_review_lost_response_page_identity_survives_restart() {
        review_runtime(Scenario::PagedLostResponse).await;
    }

    #[tokio::test]
    async fn azure_review_incomplete_post_page_identity_survives_restart() {
        review_runtime(Scenario::PagedIncompletePost).await;
    }

    #[tokio::test]
    async fn azure_review_historical_page_identity_survives_restart() {
        review_runtime(Scenario::PagedHistorical).await;
    }

    #[tokio::test]
    async fn azure_review_preexisting_page_identity_blocks_duplicate_post() {
        review_runtime(Scenario::PagedPreexisting).await;
    }

    #[tokio::test]
    async fn azure_review_preexisting_invalid_header_preserves_receipt() {
        review_runtime(Scenario::PreexistingInvalidHeader).await;
    }

    #[tokio::test]
    async fn azure_review_preexisting_count_mismatch_preserves_receipt() {
        review_runtime(Scenario::PreexistingCount).await;
    }

    #[tokio::test]
    async fn azure_review_preexisting_marker_without_ids_blocks_resend() {
        review_runtime(Scenario::PreexistingNoIds).await;
    }

    #[tokio::test]
    async fn azure_review_preexisting_invalid_before_valid_preserves_receipt() {
        review_runtime(Scenario::PreexistingInvalidBeforeValid).await;
    }

    #[tokio::test]
    async fn azure_review_preexisting_invalid_thread_id_preserves_receipt() {
        review_runtime(Scenario::PreexistingInvalidThreadId).await;
    }

    #[tokio::test]
    async fn azure_review_preexisting_invalid_comment_id_preserves_receipt() {
        review_runtime(Scenario::PreexistingInvalidCommentId).await;
    }

    #[tokio::test]
    async fn azure_review_preexisting_partial_before_valid_preserves_full_identity() {
        review_runtime(Scenario::PreexistingPartialBeforeValid).await;
    }

    #[tokio::test]
    async fn azure_review_preexisting_duplicate_on_page_blocks_duplicate_post() {
        review_runtime(Scenario::DuplicateOnPage).await;
    }

    #[tokio::test]
    async fn azure_review_conflicting_post_remembers_first_receipt_across_restart() {
        review_runtime(Scenario::DuplicateInPost).await;
    }

    #[tokio::test]
    async fn azure_review_disjoint_partial_pages_preserve_identity_after_restart() {
        review_runtime(Scenario::PagedDisjointPartial).await;
    }

    #[tokio::test]
    async fn azure_review_historical_disjoint_partial_pages_preserve_identity_after_restart() {
        review_runtime(Scenario::PagedHistoricalDisjointPartial).await;
    }

    #[tokio::test]
    async fn azure_review_duplicate_across_pages_stays_unconfirmed() {
        review_runtime(Scenario::PagedDuplicate).await;
    }

    #[tokio::test]
    async fn azure_review_rejects_inconsistent_collection_count() {
        review_runtime(Scenario::InconsistentCount).await;
    }

    #[tokio::test]
    async fn azure_review_retries_claim_when_credential_changes_before_send() {
        review_runtime(Scenario::RotatedClaim).await;
    }

    #[tokio::test]
    async fn azure_review_rejects_marker_from_wrong_actor_or_body() {
        review_runtime(Scenario::WrongAuthor).await;
        review_runtime(Scenario::WrongBody).await;
    }

    #[tokio::test]
    async fn azure_review_rejects_disallowed_action_without_mutation() {
        review_runtime(Scenario::ForbiddenAction).await;
    }

    #[tokio::test]
    async fn azure_review_cancels_when_head_moves_before_publication() {
        review_runtime(Scenario::MovedHead).await;
    }

    #[tokio::test]
    async fn azure_review_cancels_when_head_moves_during_fetch() {
        review_runtime(Scenario::MovedFetchHead).await;
    }

    #[tokio::test]
    async fn azure_review_revalidates_reviewer_after_retry_after() {
        review_runtime(Scenario::ReviewerRemovedDuringWait).await;
    }

    #[tokio::test]
    async fn azure_review_rejects_credentials_in_runtime_refs_and_names() {
        review_runtime(Scenario::SecretRef).await;
        review_runtime(Scenario::SecretName).await;
    }

    #[tokio::test]
    async fn azure_direct_uppercase_sha_reviews_and_deduplicates() {
        review_runtime(Scenario::UppercaseHead).await;
    }

    #[tokio::test]
    async fn azure_legacy_uppercase_sha_reviews_and_deduplicates() {
        review_runtime(Scenario::LegacyUppercaseHead).await;
    }

    #[tokio::test]
    async fn azure_review_rejects_reused_repository_name_during_preparation() {
        for rename_after_clone in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let git = |cwd: &std::path::Path, args: &[&str]| {
                let out = std::process::Command::new("git")
                    .current_dir(cwd)
                    .args(args)
                    .output()
                    .unwrap();
                assert!(
                    out.status.success(),
                    "{}",
                    String::from_utf8_lossy(&out.stderr)
                );
                String::from_utf8_lossy(&out.stdout).trim().to_owned()
            };
            let local = dir.path().join("local");
            std::fs::create_dir(&local).unwrap();
            git(&local, &["init", "-b", "main"]);
            std::fs::write(local.join("file"), "base").unwrap();
            git(&local, &["add", "file"]);
            git(
                &local,
                &[
                    "-c",
                    "user.name=fixture",
                    "-c",
                    "user.email=fixture@example.test",
                    "-c",
                    "commit.gpgsign=false",
                    "commit",
                    "-m",
                    "base",
                ],
            );
            let sha = git(&local, &["rev-parse", "HEAD"]);
            git(&local, &["branch", "feature"]);
            let authorized = dir.path().join("authorized.git");
            let unauthorized = dir.path().join("unauthorized.git");
            for repo in [&authorized, &unauthorized] {
                git(
                    dir.path(),
                    &[
                        "clone",
                        "--bare",
                        local.to_str().unwrap(),
                        repo.to_str().unwrap(),
                    ],
                );
            }
            let renamed = dir.path().join("renamed");
            let wrong_git = dir.path().join("wrong-git");
            let agent_started = dir.path().join("agent-started");
            let wrapper = dir.path().join("git-wrapper");
            std::fs::write(
                &wrapper,
                format!(
                    r#"#!/bin/bash
set -eu
args=()
for arg in "$@"; do
  if [[ "$arg" == "https://dev.azure.com/contoso/Project/_git/Repo" ]]; then
    if [[ -f '{renamed}' ]]; then
      touch '{wrong_git}'
      arg='{unauthorized}'
    else
      arg='{authorized}'
    fi
  elif [[ "$arg" == "https://dev.azure.com/contoso/Project/_git/Renamed" ]]; then
    arg='{authorized}'
  fi
  args+=("$arg")
done
git -c protocol.file.allow=always "${{args[@]}}"
if [[ "$1" == clone && '{rename_after_clone}' == true ]]; then touch '{renamed}'; fi
"#,
                    renamed = renamed.display(),
                    wrong_git = wrong_git.display(),
                    authorized = authorized.display(),
                    unauthorized = unauthorized.display()
                ),
            )
            .unwrap();
            let agent = dir.path().join("agent");
            std::fs::write(
                &agent,
                format!("#!/bin/sh\ntouch '{}'\nexit 1\n", agent_started.display()),
            )
            .unwrap();
            for path in [&wrapper, &agent] {
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
            }
            let actor = "33333333-3333-4333-8333-333333333333";
            let project = "11111111-1111-4111-8111-111111111111";
            let repo = "22222222-2222-4222-8222-222222222222";
            let repository =
                json!({"id":repo,"name":"Repo","project":{"id":project,"name":"Project"}});
            let pr = json!({"pullRequestId":17,"repository":repository,"status":"active","title":"Review","description":"Body","sourceRefName":"refs/heads/feature","targetRefName":"refs/heads/main","reviewers":[{"id":actor,"vote":0}],"createdBy":{"id":actor}});
            let fixture_sha = sha.clone();
            let fixture_renamed = renamed.clone();
            let fixture_repo = repository.clone();
            let fixture_pr = pr.clone();
            let (api, server) = super::common::azure_http::server(move |method,path,_,_| {
                assert_eq!(method,"GET");
                let value = if path.contains("connectionData") { json!({"authenticatedUser":{"id":actor},"authorizedUser":{"id":actor}}) }
                else if path.contains("/refs?") {
                    let is_base = path.contains("main");
                    if is_base && !rename_after_clone {std::fs::write(&fixture_renamed,"renamed").unwrap();}
                    json!({"value":[{"name":if is_base {"refs/heads/main"} else {"refs/heads/feature"},"objectId":fixture_sha}]})
                } else if path.contains("/pullrequests/17") {
                    fixture_pr.clone()
                } else if path.contains("/pullrequests?") { json!({"value":[]}) }
                else { let mut row = fixture_repo.clone(); if fixture_renamed.exists() {row["name"]=json!("Renamed");} row };
                (200,value,None)
            }).await;
            let factory = Factory::open_with_provider_apis(
                dir.path().join("app"),
                &api,
                &api,
                Arc::new(super::common::MemoryCredentials::default()),
            )
            .unwrap();
            let mut settings: Settings = serde_json::from_value(json!({"source_connectors":[{"id":"a","label":"A","type":"azure_devops","account":actor,"token":"fixture-pat","azure_devops":{"organization":"contoso","repositories":[{"project_id":project,"repository_id":repo}]}}]})).unwrap();
            settings.commands.git = wrapper.to_string_lossy().into();
            settings.commands.opencode = agent.to_string_lossy().into();
            settings.poll_interval_seconds = 3600;
            let flow = settings
                .flows
                .iter_mut()
                .find(|f| f.id == "pr_review")
                .unwrap();
            flow.nodes.truncate(1);
            flow.nodes[0].agent = "opencode".into();
            flow.nodes[0].depends_on.clear();
            factory.save_settings(settings).unwrap();
            let settings = factory.settings().unwrap();
            let source = &settings.source_connectors[0];
            let event=factory_core::context::factory::infrastructure::rest_clients::azure_devops::review::candidate(source,&source.azure_devops.as_ref().unwrap().repositories[0],&repository,&pr,&sha).unwrap().unwrap();
            let id = factory.enqueue(event).unwrap().unwrap();
            factory.start();
            let detail = tokio::time::timeout(Duration::from_secs(10), async {
                loop {
                    let detail = factory.run_detail(&id).unwrap();
                    if !matches!(detail.run.status.as_str(), "queued" | "running") {
                        break detail;
                    }
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
            })
            .await
            .unwrap();
            factory.shutdown().await;
            assert!(
                !wrong_git.exists(),
                "authenticated Git reached the reused repository name"
            );
            assert!(
                !agent_started.exists(),
                "agent received the wrong workspace"
            );
            assert_eq!(detail.run.status, "failed", "{:?}", detail.run.error);
            assert!(detail
                .run
                .error
                .as_deref()
                .unwrap()
                .contains("destination changed"));
            assert!(renamed.exists());
            assert!(!wrong_git.exists() && !agent_started.exists());
            assert!(detail.azure_review_snapshot.is_none());
            assert!(!dir.path().join("app/workspaces").join(&id).exists());
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
        }
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Scenario {
        UppercaseHead,
        LegacyUppercaseHead,
        Normal,
        ReviewerRemovedDuringWait,
        SecretRef,
        SecretName,
        MovedBase,
        FinalHeadDuringWait,
        MissingCodexBinding,
        MovedHead,
        MovedFetchHead,
        RateLimited,
        PersistentRate,
        LostResponse,
        MissingReceiptAuthor,
        MissingThreadId,
        MissingCommentId,
        ConflictingReceiptAuthor,
        ConflictingReceiptBody,
        ConflictingPartialId,
        InterruptedPartialId,
        GetPartialId,
        HistoricalGetPartialId,
        HistoricalPartialId,
        PagedLostResponse,
        PagedIncompletePost,
        PagedHistorical,
        PagedPreexisting,
        PreexistingCount,
        PreexistingInvalidHeader,
        PreexistingNoIds,
        PreexistingInvalidBeforeValid,
        PreexistingInvalidThreadId,
        PreexistingInvalidCommentId,
        PreexistingPartialBeforeValid,
        PagedDuplicate,
        PagedDisjointPartial,
        PagedHistoricalDisjointPartial,
        DuplicateOnPage,
        DuplicateInPost,
        InconsistentCount,
        IncompleteListedReceipt,
        RotatedClaim,
        WrongAuthor,
        WrongBody,
        ForbiddenAction,
    }

    async fn review_runtime(scenario: Scenario) {
        let move_base = scenario == Scenario::MovedBase;
        let move_head = scenario == Scenario::MovedHead;
        let move_fetch_head = scenario == Scenario::MovedFetchHead;
        let rate_limit = scenario == Scenario::RateLimited;
        let persistent_rate = Arc::new(std::sync::atomic::AtomicBool::new(
            scenario == Scenario::PersistentRate,
        ));
        let fixture_rate = persistent_rate.clone();
        let duplicate_post = scenario == Scenario::DuplicateInPost;
        let disjoint_pages = matches!(
            scenario,
            Scenario::PagedDisjointPartial | Scenario::PagedHistoricalDisjointPartial
        );
        let historical = matches!(
            scenario,
            Scenario::PagedHistorical | Scenario::PagedHistoricalDisjointPartial
        );
        let paged = matches!(
            scenario,
            Scenario::PagedLostResponse
                | Scenario::PagedIncompletePost
                | Scenario::PagedHistorical
                | Scenario::PagedPreexisting
                | Scenario::PreexistingCount
                | Scenario::PreexistingInvalidHeader
                | Scenario::PreexistingNoIds
                | Scenario::PreexistingInvalidBeforeValid
                | Scenario::PreexistingInvalidThreadId
                | Scenario::PreexistingInvalidCommentId
                | Scenario::PreexistingPartialBeforeValid
                | Scenario::PagedDuplicate
                | Scenario::PagedDisjointPartial
                | Scenario::PagedHistoricalDisjointPartial
                | Scenario::DuplicateOnPage
                | Scenario::DuplicateInPost
        );
        let preexisting = matches!(
            scenario,
            Scenario::PagedPreexisting
                | Scenario::DuplicateOnPage
                | Scenario::PreexistingCount
                | Scenario::PreexistingInvalidHeader
                | Scenario::PreexistingNoIds
                | Scenario::PreexistingInvalidBeforeValid
                | Scenario::PreexistingInvalidThreadId
                | Scenario::PreexistingInvalidCommentId
                | Scenario::PreexistingPartialBeforeValid
        );
        let lose_response = paged && scenario != Scenario::PagedIncompletePost && !duplicate_post
            || matches!(
                scenario,
                Scenario::LostResponse
                    | Scenario::WrongAuthor
                    | Scenario::WrongBody
                    | Scenario::HistoricalGetPartialId
            );
        let rotate_claim = scenario == Scenario::RotatedClaim;
        let decision = match scenario {
            Scenario::LostResponse | Scenario::WrongAuthor | Scenario::WrongBody => {
                "REQUEST_CHANGES"
            }
            Scenario::RotatedClaim => "COMMENT",
            _ => "APPROVE",
        };
        let forbidden = scenario == Scenario::ForbiddenAction;
        let actor = "33333333-3333-4333-8333-333333333333";
        let project = "11111111-1111-4111-8111-111111111111";
        let repo = "22222222-2222-4222-8222-222222222222";
        let head = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let fetch_head = if move_fetch_head {
            "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee"
        } else {
            head
        };
        let base_sha = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        let second_base = "dddddddddddddddddddddddddddddddddddddddd";
        let dir = tempfile::tempdir().unwrap();
        let base_file = dir.path().join("base");
        std::fs::write(&base_file, base_sha).unwrap();
        let fixture_base = base_file.clone();
        let head_file = dir.path().join("head");
        std::fs::write(&head_file, head).unwrap();
        let fixture_head = head_file.clone();
        let repository =
            json!({"id":repo,"name":"My Repo","project":{"id":project,"name":"My Project"}});
        let pr = json!({"pullRequestId":17,"repository":repository,"status":"active","title":"Review","description":"Body","sourceRefName":"refs/heads/feature","targetRefName":"refs/heads/main","reviewers":[{"id":actor,"vote":0}],"createdBy":{"id":actor},"lastMergeSourceCommit":{"commitId":"cccccccccccccccccccccccccccccccccccccccc"}});
        let direct_pr = pr.clone();
        let direct_repo = repository.clone();
        let started = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let fixture_started = started.clone();
        let git_calls = dir.path().join("git-calls");
        let state = Mutex::new((false, false, 0));
        let threads = Arc::new(Mutex::new(Vec::<Value>::new()));
        let rows = threads.clone();
        let posts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let fixture_posts = posts.clone();
        let reconciliations = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let fixture_reconciliations = reconciliations.clone();
        let continuations = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let fixture_continuations = continuations.clone();
        let mutating_reads = std::sync::atomic::AtomicUsize::new(0);
        let (api,server)=super::common::azure_http::server_with_continuation(move |method,path,headers,body| {
            let mut state = state.lock().unwrap();
            let (listed, removed, delays) = &mut *state;
            assert!(headers.lines().any(|line| line == "authorization: Basic OmZpeHR1cmUtcGF0" || line == "authorization: Basic OnJvdGF0ZWQ="));
            assert!(matches!(method, "GET" | "POST"));
            assert!(path.starts_with("/contoso/"),"{path}");
            assert!(!path.contains("/wit/"));
            let value=if path.contains("connectionData") {json!({"authenticatedUser":{"id":actor},"authorizedUser":{"id":actor}})}
            else if path.contains("/threads") {
                if method=="POST" {
                    fixture_posts.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let content=body["comments"][0]["content"].as_str().unwrap();
                    assert!(content.starts_with(&format!("AI Factory · {decision}")));
                    assert!(content.contains(&format!("Reviewed head: {head}")));
                    let base=std::fs::read_to_string(&fixture_base).unwrap();
                    assert!(content.contains(&format!("Checked base: {base}")));
                    let mut rows=rows.lock().unwrap();
                    let row=json!({"id":42+rows.len(),"comments":[{"id":1,"content":content,"author":{"id":actor}}]});
                    rows.push(row.clone());
                    if matches!(scenario, Scenario::GetPartialId | Scenario::PagedIncompletePost) { return (200,json!({}),None,None); }
                    if lose_response && rows.len() == 1 { return (0,Value::Null,None,None); }
                    if move_base && rows.len()==1 {std::fs::write(&fixture_base,second_base).unwrap();}
                    let mut receipt = row;
                    match scenario {
                        Scenario::DuplicateInPost => {
                            let mut duplicate = receipt["comments"][0].clone();
                            duplicate["id"] = json!(9);
                            receipt["comments"].as_array_mut().unwrap().push(duplicate);
                        }
                        Scenario::MissingReceiptAuthor => {receipt["comments"][0].as_object_mut().unwrap().remove("author");}
                        Scenario::MissingThreadId => {receipt.as_object_mut().unwrap().remove("id");}
                        Scenario::MissingCommentId => {receipt["comments"][0].as_object_mut().unwrap().remove("id");}
                        Scenario::ConflictingReceiptAuthor => {receipt["comments"][0]["author"]["id"] = json!("44444444-4444-4444-8444-444444444444");}
                        Scenario::ConflictingReceiptBody => {receipt["comments"][0]["content"] = json!(format!("Changed content\n{content}"));}
                        Scenario::ConflictingPartialId | Scenario::InterruptedPartialId => {receipt["id"] = json!(99); receipt["comments"][0].as_object_mut().unwrap().remove("author");}
                        Scenario::HistoricalPartialId if rows.len() == 1 => {receipt["comments"][0]["id"] = json!(9); receipt["comments"][0].as_object_mut().unwrap().remove("author");}
                        Scenario::IncompleteListedReceipt | Scenario::InconsistentCount => {receipt["comments"][0].as_object_mut().unwrap().remove("author");}
                        _ => {}
                    }
                    receipt
                } else {
                    *listed = true;
                    let mut listed_rows = rows.lock().unwrap().clone();
                    if paged && path.contains("continuationToken=next") {
                        fixture_continuations.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        return if disjoint_pages {
                            listed_rows[0].as_object_mut().unwrap().remove("id");
                            listed_rows[0]["comments"][0]["id"] = json!(9);
                            (200, json!({"value":listed_rows}), None, None)
                        } else if scenario == Scenario::PagedDuplicate {
                            (200, json!({"value":listed_rows}), None, None)
                        } else {
                            (500, json!({}), None, None)
                        };
                    }
                    if !listed_rows.is_empty() {
                        let read = fixture_reconciliations.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        if paged && read == 0 && !duplicate_post {
                            if disjoint_pages {
                                listed_rows[0]["comments"][0].as_object_mut().unwrap().remove("id");
                                return (200, json!({"value":listed_rows}), None, Some("next".into()));
                            }
                            if scenario == Scenario::PreexistingCount {
                                return (200, json!({"count":2,"value":listed_rows}), None, None);
                            }
                            if scenario == Scenario::PreexistingInvalidHeader {
                                return (200, json!({"value":listed_rows}), None, Some("é".into()));
                            }
                            if scenario == Scenario::PreexistingNoIds {
                                listed_rows[0].as_object_mut().unwrap().remove("id");
                                listed_rows[0]["comments"][0].as_object_mut().unwrap().remove("id");
                                return (200, json!({"value":listed_rows}), None, None);
                            }
                            if scenario == Scenario::PreexistingInvalidBeforeValid {
                                listed_rows.insert(0, json!({"id":99,"comments":"invalid"}));
                                return (200, json!({"value":listed_rows}), None, None);
                            }
                            if scenario == Scenario::PreexistingInvalidThreadId {
                                listed_rows[0]["id"] = json!("invalid");
                                return (200, json!({"value":listed_rows}), None, None);
                            }
                            if scenario == Scenario::PreexistingInvalidCommentId {
                                listed_rows[0]["comments"][0]["id"] = json!("invalid");
                                return (200, json!({"value":listed_rows}), None, None);
                            }
                            if scenario == Scenario::PreexistingPartialBeforeValid {
                                let mut partial = listed_rows[0].clone();
                                partial["comments"][0]["id"] = json!("invalid");
                                listed_rows.insert(0, partial);
                                return (200, json!({"value":listed_rows}), None, None);
                            }
                            if scenario == Scenario::DuplicateOnPage {
                                let mut duplicate = listed_rows[0].clone();
                                duplicate["id"] = json!(99);
                                listed_rows.push(duplicate);
                                return (200, json!({"value":listed_rows}), None, None);
                            }
                            return (200, json!({"value":listed_rows}), None, Some("next".into()));
                        }
                        if matches!(scenario, Scenario::InterruptedPartialId | Scenario::HistoricalPartialId) && read == 0 {
                            return (500,json!({}),None,None);
                        }
                        if scenario == Scenario::InconsistentCount {
                            if let Some(count) = [json!(2),json!("1"),json!(null),json!(-1),json!(1.5)].get(read) {
                                return (200,json!({"count":count,"value":listed_rows}),None,None);
                            }
                            return (200,json!({"count":listed_rows.len(),"value":listed_rows}),None,None);
                        }
                        if scenario == Scenario::GetPartialId && read == 0 {
                            listed_rows[0]["id"] = json!(99);
                            listed_rows[0]["comments"][0].as_object_mut().unwrap().remove("author");
                        }
                        if scenario == Scenario::HistoricalGetPartialId && read == 0 {
                            listed_rows[0]["comments"][0]["id"] = json!(9);
                            listed_rows[0]["comments"][0].as_object_mut().unwrap().remove("author");
                        }
                        if scenario == Scenario::IncompleteListedReceipt {
                            listed_rows[0]["comments"][0].as_object_mut().unwrap().remove("author");
                        }
                    }
                    json!({"value":listed_rows})
                }
            } else if path.contains("pullrequests/17") {
                let mut pr = pr.clone();
                if *removed { pr["reviewers"] = json!([]); }
                if scenario == Scenario::SecretRef && fixture_started.load(std::sync::atomic::Ordering::SeqCst) {
                    pr["sourceRefName"] = json!("refs/heads/fixture-pat");
                }
                pr
            }
            else if path.contains("pullrequests?") {if path.contains("%24skip=0"){json!({"value":[{"pullRequestId":17}]})}else{json!({"value":[]})}}
            else if path.contains("/refs?"){if path.contains("main"){json!({"value":[{"name":"refs/heads/main","objectId":std::fs::read_to_string(&fixture_base).unwrap()}]})}else{json!({"value":[{"name":if scenario == Scenario::SecretRef && fixture_started.load(std::sync::atomic::Ordering::SeqCst) {"refs/heads/fixture-pat"} else {"refs/heads/feature"},"objectId":std::fs::read_to_string(&fixture_head).unwrap()}]})}}
            else {
                let mut repository = repository.clone();
                if scenario == Scenario::SecretName && fixture_started.load(std::sync::atomic::Ordering::SeqCst) {
                    repository["name"] = json!("fixture-pat");
                }
                repository
            };
            if scenario == Scenario::FinalHeadDuringWait && path.contains("/refs?") && path.contains("feature") && !rows.lock().unwrap().is_empty()
                && mutating_reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 1 {
                std::fs::write(&fixture_head, "e".repeat(40)).unwrap();
                return (200,value,Some(1),None);
            }
            let final_ref = path.contains("/refs?") && path.contains("main");
            if scenario == Scenario::ReviewerRemovedDuringWait && *listed && final_ref && !*removed {
                *removed = true;
                return (200,value,Some(1),None);
            }
            if *listed && final_ref && fixture_rate.load(std::sync::atomic::Ordering::SeqCst) { return (200,value,Some(0),None); }
            if rate_limit && final_ref && *delays < 6 {
                *delays += 1;
                return (200,value,Some(0),None);
            }
            (200,value,None,None)
        }).await;
        let git = dir.path().join("git");
        std::fs::write(&git,format!(r#"#!/bin/sh
set -eu
touch '{git_calls}'
case "$1" in
clone|fetch)
  test "$GIT_CONFIG_VALUE_6" = 'Authorization: Basic OmZpeHR1cmUtcGF0' || test "$GIT_CONFIG_VALUE_6" = 'Authorization: Basic OnJvdGF0ZWQ='
  case "$*" in *fixture-pat*|*rotated*) exit 7;; esac
  test -z "${{GH_TOKEN:-}}"
  ;;
rev-parse)
  case "$*" in *refs/ai-factory/base*) cat '{base_file}';; *refs/ai-factory/head*) echo {fetch_head};; *) exit 2;; esac
  ;;
checkout) ;;
*) exit 3;;
esac
"#,base_file=base_file.display(),git_calls=git_calls.display())).unwrap();
        let agent = dir.path().join("agent");
        std::fs::write(&agent,format!(r#"#!/bin/sh
set -eu
cat >/dev/null
test "$AI_FACTORY_PR_HEAD_SHA" = aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
test "$AI_FACTORY_PR_BASE_SHA" = "$(cat '{base_file}')"
test -z "${{GH_TOKEN:-}}"
test -z "${{AZURE_DEVOPS_EXT_PAT:-}}"
if [ '{move_head}' = true ]; then
  printf '%s' eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee > '{head_file}'
fi
if [ '{forbidden}' = true ]; then
  printf '%s' '{{"status":"succeeded","summary":"Forbidden","artifacts":[],"data":{{"merge":{{"method":"squash"}}}}}}' > "$AI_FACTORY_RESULT_PATH"
else
  printf '%s' '{{"status":"succeeded","summary":"Reviewed","artifacts":[],"data":{{"review":{{"event":"{decision}","body":"Looks correct"}}}}}}' > "$AI_FACTORY_RESULT_PATH"
fi
"#,base_file=base_file.display(),head_file=head_file.display())).unwrap();
        for path in [&git, &agent] {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let credentials = Arc::new(super::common::MemoryCredentials::default());
        let factory = Factory::open_with_provider_apis(
            dir.path().join("app"),
            &api,
            &api,
            credentials.clone(),
        )
        .unwrap();
        let mut settings:Settings=serde_json::from_value(json!({"source_connectors":[{"id":"a","label":"A","type":"azure_devops","account":actor,"token":"fixture-pat","azure_devops":{"organization":"contoso","repositories":[{"project_id":project,"repository_id":repo}]}}]})).unwrap();
        settings.commands.git = git.to_string_lossy().into();
        settings.commands.opencode = agent.to_string_lossy().into();
        settings.poll_interval_seconds = 3600;
        let flow = settings
            .flows
            .iter_mut()
            .find(|flow| flow.id == "pr_review")
            .unwrap();
        flow.nodes.truncate(1);
        flow.nodes[0].agent = if scenario == Scenario::MissingCodexBinding {
            "codex"
        } else {
            "opencode"
        }
        .into();
        flow.nodes[0].depends_on.clear();
        factory.save_settings(settings).unwrap();
        if matches!(
            scenario,
            Scenario::UppercaseHead | Scenario::LegacyUppercaseHead
        ) {
            let settings = factory.settings().unwrap();
            let source = &settings.source_connectors[0];
            let mut event = factory_core::context::factory::infrastructure::rest_clients::azure_devops::review::candidate(source, &source.azure_devops.as_ref().unwrap().repositories[0], &direct_repo, &direct_pr, head).unwrap().unwrap();
            event.head_sha = head.to_ascii_uppercase();
            let id = factory.enqueue(event.clone()).unwrap().unwrap();
            assert_eq!(factory.run_detail(&id).unwrap().event.head_sha, head);
            assert!(factory.enqueue(event).unwrap().is_none());
            if scenario == Scenario::LegacyUppercaseHead {
                rusqlite::Connection::open(dir.path().join("app/factory.sqlite3"))
                    .unwrap()
                    .execute(
                        "UPDATE runs SET event=json_set(event,'$.head_sha',?1) WHERE id=?2",
                        rusqlite::params![head.to_ascii_uppercase(), id],
                    )
                    .unwrap();
            }
        } else {
            factory.poll_now().await.unwrap();
        }
        let db_path = dir.path().join("app/factory.sqlite3");
        if rotate_claim {
            use factory_core::Credentials;
            credentials.set("rotated-fixture-key", "rotated").unwrap();
            let db = rusqlite::Connection::open(&db_path).unwrap();
            db.execute_batch("CREATE TRIGGER rotate_review AFTER INSERT ON observations WHEN NEW.key LIKE 'azure-action:%' BEGIN UPDATE source_credential_refs SET reference='rotated-fixture-key' WHERE connector_id='a'; END;").unwrap();
        }
        started.store(true, std::sync::atomic::Ordering::SeqCst);
        factory.start();
        let result = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let runs = factory.snapshot().unwrap().runs;
                if let Some(run) = runs
                    .first()
                    .filter(|run| !matches!(run.status.as_str(), "queued" | "running"))
                {
                    break run.clone();
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await;
        factory.shutdown().await;
        let mut run = result.unwrap();
        if paged {
            assert_eq!(run.status, "failed", "{:?}", run.error);
            assert_eq!(threads.lock().unwrap().len(), 1);
            let db = rusqlite::Connection::open(&db_path).unwrap();
            let receipt = || -> Value {
                use rusqlite::OptionalExtension;
                let raw: Option<String> = db.query_row("SELECT json FROM observations WHERE key LIKE 'azure-action:%' AND json_extract(json,'$.snapshot.base_sha')=?1", [base_sha], |r|r.get(0)).optional().unwrap();
                raw.map(|raw| serde_json::from_str(&raw).unwrap())
                    .unwrap_or(Value::Null)
            };
            // The first attempt lost its POST response, received a conflicting
            // POST receipt, or immediately reconciled an incomplete response.
            if duplicate_post {
                assert!(run.error.as_deref().unwrap().contains("conflicts"));
                assert_eq!(posts.load(std::sync::atomic::Ordering::SeqCst), 1);
                assert_eq!(reconciliations.load(std::sync::atomic::Ordering::SeqCst), 0);
                assert_eq!(receipt()["state"], "Sending");
            }
            drop(factory);
            if scenario != Scenario::PagedIncompletePost && !duplicate_post {
                assert_eq!(receipt()["state"], "Sending");
                assert!(receipt()["expected_thread_id"].is_null());
                if preexisting {
                    // Model a preexisting server thread with no local claim.
                    db.execute(
                        "DELETE FROM observations WHERE key LIKE 'azure-action:%'",
                        [],
                    )
                    .unwrap();
                }
                if historical {
                    std::fs::write(&base_file, second_base).unwrap();
                }
            }
            let original = threads.lock().unwrap()[0].clone();
            let first_retry = if scenario == Scenario::PagedIncompletePost || duplicate_post {
                1
            } else {
                0
            };
            let no_ids = scenario == Scenario::PreexistingNoIds;
            let invalid_thread_id = scenario == Scenario::PreexistingInvalidThreadId;
            let invalid_comment_id = scenario == Scenario::PreexistingInvalidCommentId;
            for step in first_retry..=if no_ids { 2 } else { 3 } {
                if step == 1 {
                    assert_eq!(
                        continuations.load(std::sync::atomic::Ordering::SeqCst),
                        usize::from(
                            !matches!(
                                scenario,
                                Scenario::DuplicateOnPage
                                    | Scenario::PreexistingCount
                                    | Scenario::PreexistingInvalidHeader
                                    | Scenario::PreexistingNoIds
                                    | Scenario::PreexistingInvalidBeforeValid
                                    | Scenario::PreexistingInvalidThreadId
                                    | Scenario::PreexistingInvalidCommentId
                                    | Scenario::PreexistingPartialBeforeValid
                            ) && !duplicate_post
                        )
                    );
                    let action = receipt();
                    assert_eq!(action["state"], "Sending");
                    assert_eq!(
                        action["expected_thread_id"],
                        if no_ids || invalid_thread_id {
                            Value::Null
                        } else {
                            json!(42)
                        }
                    );
                    assert_eq!(
                        action["expected_comment_id"],
                        if no_ids || invalid_comment_id || disjoint_pages {
                            Value::Null
                        } else {
                            json!(1)
                        }
                    );
                    assert_eq!(
                        threads.lock().unwrap().len(),
                        if historical && disjoint_pages { 2 } else { 1 }
                    );
                    if preexisting {
                        threads.lock().unwrap().clear();
                    } else {
                        let mut rows = threads.lock().unwrap();
                        if disjoint_pages {
                            rows[0].as_object_mut().unwrap().remove("id");
                        } else {
                            rows[0]["id"] = json!(99);
                        }
                        rows[0]["comments"][0]["id"] = json!(9);
                    }
                }
                if step == 2 {
                    if preexisting {
                        let mut conflicting = original.clone();
                        if invalid_thread_id {
                            conflicting["comments"][0]["id"] = json!(9);
                        } else if !no_ids {
                            conflicting["id"] = json!(99);
                        }
                        threads.lock().unwrap().push(conflicting);
                    } else {
                        threads.lock().unwrap()[0] = original.clone();
                    }
                }
                if step == 3 && preexisting {
                    threads.lock().unwrap()[0] = original.clone();
                }
                let reopened = Factory::open_with_provider_apis(
                    dir.path().join("app"),
                    &api,
                    &api,
                    credentials.clone(),
                )
                .unwrap();
                let retry = reopened.retry(&run.id).unwrap();
                reopened.start();
                run = tokio::time::timeout(Duration::from_secs(10), async {
                    loop {
                        let detail = reopened.run_detail(&retry).unwrap();
                        if !matches!(detail.run.status.as_str(), "queued" | "running") {
                            break detail.run;
                        }
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                })
                .await
                .unwrap();
                reopened.shutdown().await;
                drop(reopened);
                let should_confirm = if preexisting {
                    step == if no_ids { 2 } else { 3 }
                } else {
                    step >= 2
                };
                assert_eq!(
                    run.status,
                    if should_confirm || historical && (step >= 1 || disjoint_pages) {
                        "succeeded"
                    } else {
                        "failed"
                    },
                    "step {step}: {:?}",
                    run.error
                );
                let action = receipt();
                assert_eq!(
                    action["expected_thread_id"],
                    if no_ids && step < 2 || invalid_thread_id && step < 3 {
                        Value::Null
                    } else {
                        json!(42)
                    }
                );
                assert_eq!(
                    action["expected_comment_id"],
                    if no_ids && step < 2
                        || invalid_comment_id && step < 3
                        || disjoint_pages && step < 2
                    {
                        Value::Null
                    } else {
                        json!(1)
                    }
                );
                if should_confirm {
                    assert_eq!(
                        action["state"],
                        json!({"Confirmed":{"thread_id":42,"comment_id":1}})
                    );
                } else {
                    assert_eq!(action["state"], "Sending");
                }
                assert_eq!(
                    posts.load(std::sync::atomic::Ordering::SeqCst),
                    if historical && (step >= 1 || disjoint_pages) {
                        2
                    } else {
                        1
                    }
                );
                assert_eq!(
                    threads.lock().unwrap().len(),
                    if preexisting && step == 1 {
                        0
                    } else if historical && (step >= 1 || disjoint_pages) {
                        2
                    } else {
                        1
                    }
                );
            }
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
        if scenario == Scenario::MissingCodexBinding {
            assert_eq!(run.status, "blocked", "{:?}", run.error);
            let detail = factory.run_detail(&run.id).unwrap();
            let summary = detail.nodes[0].result.as_ref().unwrap()["summary"]
                .as_str()
                .unwrap();
            assert!(
                summary.contains("No Codex account assigned to this source connector"),
                "{summary}"
            );
            assert!(threads.lock().unwrap().is_empty());
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
        if matches!(
            scenario,
            Scenario::ConflictingReceiptAuthor
                | Scenario::ConflictingReceiptBody
                | Scenario::ConflictingPartialId
                | Scenario::IncompleteListedReceipt
        ) {
            assert_eq!(run.status, "failed", "{:?}", run.error);
            assert_eq!(threads.lock().unwrap().len(), 1);
            let error = run.error.as_deref().unwrap();
            assert!(
                error.contains("conflicts") || error.contains("Incomplete Azure review receipt"),
                "{error}"
            );
            let sending: u32 = rusqlite::Connection::open(&db_path).unwrap()
                .query_row("SELECT count(*) FROM observations WHERE key LIKE 'azure-action:%' AND json_extract(json,'$.state')='Sending'", [], |r|r.get(0)).unwrap();
            assert_eq!(sending, 1);
            assert_eq!(
                reconciliations.load(std::sync::atomic::Ordering::SeqCst),
                usize::from(matches!(
                    scenario,
                    Scenario::ConflictingPartialId | Scenario::IncompleteListedReceipt
                ))
            );
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
        if matches!(
            scenario,
            Scenario::InterruptedPartialId
                | Scenario::HistoricalPartialId
                | Scenario::GetPartialId
                | Scenario::HistoricalGetPartialId
                | Scenario::InconsistentCount
        ) {
            assert_eq!(run.status, "failed", "{:?}", run.error);
            assert_eq!(threads.lock().unwrap().len(), 1);
            drop(factory);
            let reopened =
                Factory::open_with_provider_apis(dir.path().join("app"), &api, &api, credentials)
                    .unwrap();
            reopened.start();
            let final_attempt = match scenario {
                Scenario::InconsistentCount => 6,
                Scenario::HistoricalGetPartialId => 4,
                _ => 3,
            };
            for attempt in 2..=final_attempt {
                if matches!(
                    scenario,
                    Scenario::HistoricalPartialId | Scenario::HistoricalGetPartialId
                ) {
                    if attempt == 2 {
                        std::fs::write(&base_file, second_base).unwrap();
                    } else if attempt == final_attempt {
                        threads.lock().unwrap()[0]["comments"][0]["id"] = json!(9);
                    }
                }
                if attempt == 3
                    && matches!(
                        scenario,
                        Scenario::InterruptedPartialId | Scenario::GetPartialId
                    )
                {
                    threads.lock().unwrap()[0]["id"] = json!(99);
                }
                let retry = reopened.retry(&run.id).unwrap();
                run = tokio::time::timeout(Duration::from_secs(10), async {
                    loop {
                        let detail = reopened.run_detail(&retry).unwrap();
                        if !matches!(detail.run.status.as_str(), "queued" | "running") {
                            break detail.run;
                        }
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                })
                .await
                .unwrap();
                if matches!(
                    scenario,
                    Scenario::HistoricalPartialId | Scenario::HistoricalGetPartialId
                ) {
                    assert_eq!(run.status, "succeeded", "{:?}", run.error);
                    assert_eq!(threads.lock().unwrap().len(), 2);
                    let raw: String = rusqlite::Connection::open(&db_path).unwrap()
                        .query_row("SELECT json FROM observations WHERE key LIKE 'azure-action:%' AND json_extract(json,'$.snapshot.base_sha')=?1", [base_sha], |r|r.get(0)).unwrap();
                    let action: Value = serde_json::from_str(&raw).unwrap();
                    assert_eq!(action["expected_comment_id"], 9);
                    if attempt < final_attempt {
                        assert_eq!(action["state"], "Sending");
                    } else {
                        assert_eq!(action["state"]["Confirmed"]["comment_id"], 9);
                    }
                    continue;
                }
                assert_eq!(threads.lock().unwrap().len(), 1);
                if attempt < final_attempt {
                    assert_eq!(run.status, "failed", "{:?}", run.error);
                    let sending: u32 = rusqlite::Connection::open(&db_path).unwrap()
                        .query_row("SELECT count(*) FROM observations WHERE key LIKE 'azure-action:%' AND json_extract(json,'$.state')='Sending'", [], |r|r.get(0)).unwrap();
                    assert_eq!(sending, 1);
                } else {
                    assert_eq!(run.status, "succeeded", "{:?}", run.error);
                    let confirmed: i64 = rusqlite::Connection::open(&db_path).unwrap()
                        .query_row("SELECT json_extract(json,'$.state.Confirmed.thread_id') FROM observations WHERE key LIKE 'azure-action:%'", [], |r|r.get(0)).unwrap();
                    assert_eq!(
                        confirmed,
                        if matches!(
                            scenario,
                            Scenario::InterruptedPartialId | Scenario::GetPartialId
                        ) {
                            99
                        } else {
                            42
                        }
                    );
                }
            }
            reopened.shutdown().await;
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
        if scenario == Scenario::FinalHeadDuringWait {
            assert_eq!(threads.lock().unwrap().len(), 1);
            assert_eq!(run.status, "cancelled", "{:?}", run.error);
            let confirmed: u32 = rusqlite::Connection::open(&db_path).unwrap()
                .query_row("SELECT count(*) FROM observations WHERE key LIKE 'azure-action:%' AND json_extract(json,'$.state.Confirmed.thread_id')=42", [], |r| r.get(0)).unwrap();
            assert_eq!(confirmed, 1);
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
        if scenario == Scenario::ReviewerRemovedDuringWait {
            assert!(threads.lock().unwrap().is_empty(), "stale thread published");
            assert_eq!(run.status, "cancelled", "{:?}", run.error);
            let claims: i64 = rusqlite::Connection::open(&db_path)
                .unwrap()
                .query_row(
                    "SELECT COUNT(*) FROM observations WHERE key LIKE 'azure-action:%'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(claims, 0);
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
        if matches!(scenario, Scenario::SecretRef | Scenario::SecretName) {
            assert_eq!(run.status, "failed", "{:?}", run.error);
            assert!(!git_calls.exists(), "reflected credential reached Git");
            assert!(threads.lock().unwrap().is_empty());
            assert!(run.error.as_deref().unwrap().contains("credential"));
            assert!(!run.error.as_deref().unwrap().contains("fixture-pat"));
            let count: i64 = rusqlite::Connection::open(&db_path).unwrap()
                .query_row("SELECT COUNT(*) FROM observations WHERE key LIKE '%workspace:%' OR key LIKE 'azure-review-snapshot:%'", [], |r| r.get(0)).unwrap();
            assert_eq!(count, 0);
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
        if move_head || move_fetch_head {
            assert_eq!(run.status, "cancelled", "{:?}", run.error);
            assert!(threads.lock().unwrap().is_empty());
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
        if forbidden {
            assert_eq!(run.status, "failed", "{:?}", run.error);
            assert!(threads.lock().unwrap().is_empty());
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
        if scenario == Scenario::PersistentRate {
            assert_eq!(run.status, "failed", "{:?}", run.error);
            assert!(run.error.as_deref().unwrap().contains("retry later"));
            assert!(threads.lock().unwrap().is_empty());
            persistent_rate.store(false, std::sync::atomic::Ordering::SeqCst);
        }
        if move_base || lose_response || rotate_claim || scenario == Scenario::PersistentRate {
            assert_eq!(run.status, "failed", "{:?}", run.error);
            if move_base {
                assert!(run.error.as_ref().unwrap().contains("base"));
            }
            if rotate_claim {
                assert!(threads.lock().unwrap().is_empty());
                rusqlite::Connection::open(&db_path)
                    .unwrap()
                    .execute_batch("DROP TRIGGER rotate_review")
                    .unwrap();
            }
            let factory_core::RunView::Available { detail } = factory.run_view(&run.id).unwrap()
            else {
                panic!("missing run")
            };
            let old_snapshot = detail.azure_review_snapshot.unwrap();
            if scenario == Scenario::WrongAuthor {
                threads.lock().unwrap()[0]["comments"][0]["author"]["id"] =
                    json!("44444444-4444-4444-8444-444444444444");
            }
            if scenario == Scenario::WrongBody {
                let mut rows = threads.lock().unwrap();
                let content = rows[0]["comments"][0]["content"].as_str().unwrap();
                rows[0]["comments"][0]["content"] = json!(format!("Changed content\n{content}"));
            }
            assert_eq!(old_snapshot.base_sha, base_sha);
            drop(factory);
            let reopened =
                Factory::open_with_provider_apis(dir.path().join("app"), &api, &api, credentials)
                    .unwrap();
            reopened.start();
            for attempt in 2..=3 {
                let retry = reopened.retry(&run.id).unwrap();
                run = tokio::time::timeout(Duration::from_secs(10), async {
                    loop {
                        let detail = reopened.run_detail(&retry).unwrap();
                        if !matches!(detail.run.status.as_str(), "queued" | "running") {
                            break detail.run;
                        }
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                })
                .await
                .unwrap();
                if matches!(scenario, Scenario::WrongAuthor | Scenario::WrongBody) {
                    assert_eq!(run.status, "failed", "{:?}", run.error);
                    assert!(run.error.as_ref().unwrap().contains("marker"));
                    assert_eq!(threads.lock().unwrap().len(), 1);
                    break;
                }
                assert_eq!(run.status, "succeeded", "{:?}", run.error);
                assert_eq!(run.attempt, attempt);
                assert_eq!(
                    reopened
                        .run_detail(&run.id)
                        .unwrap()
                        .azure_review_snapshot
                        .unwrap()
                        .base_sha,
                    if move_base { second_base } else { base_sha }
                );
                assert_eq!(threads.lock().unwrap().len(), if move_base { 2 } else { 1 });
            }
            reopened.shutdown().await;
        } else {
            assert_eq!(run.status, "succeeded", "{:?}", run.error);
            assert_eq!(threads.lock().unwrap().len(), 1);
            if matches!(
                scenario,
                Scenario::MissingReceiptAuthor
                    | Scenario::MissingThreadId
                    | Scenario::MissingCommentId
            ) {
                let confirmed: u32 = rusqlite::Connection::open(&db_path).unwrap()
                    .query_row("SELECT count(*) FROM observations WHERE key LIKE 'azure-action:%' AND json_extract(json,'$.state.Confirmed.thread_id')=42 AND json_extract(json,'$.state.Confirmed.comment_id')=1", [], |r| r.get(0)).unwrap();
                assert_eq!(confirmed, 1);
                assert_eq!(reconciliations.load(std::sync::atomic::Ordering::SeqCst), 1);
            }
            if matches!(
                scenario,
                Scenario::UppercaseHead | Scenario::LegacyUppercaseHead
            ) {
                factory.delete_run(&run.id).unwrap();
                // Reopen before automatic polling to verify durable consumption.
                drop(factory);
                let reopened = Factory::open_with_provider_apis(
                    dir.path().join("app"),
                    &api,
                    &api,
                    credentials,
                )
                .unwrap();
                reopened.poll_now().await.unwrap();
                assert!(reopened.snapshot().unwrap().runs.is_empty());
            }
        }
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
    }
}
