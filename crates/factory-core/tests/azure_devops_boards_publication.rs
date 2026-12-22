use factory_core::{AzureIssueWorkspace, AzurePublishedPr};

#[test]
fn azure_work_item_publication_records_verified_link_separately() {
    let workspace = AzureIssueWorkspace {
        repository: "azure.devops.contoso/project.repo".into(),
        base_ref: "refs/heads/trunk".into(),
        base_sha: "a".repeat(40),
        branch: "ai-factory/17".into(),
    };
    assert_eq!(
        serde_json::to_value(workspace).unwrap()["base_ref"],
        "refs/heads/trunk"
    );
    let result = AzurePublishedPr {
        number: 17,
        url: "https://dev.azure.com/contoso/project/_git/repo/pullrequest/17".into(),
        head_sha: "b".repeat(40),
        linked: false,
    };
    assert_eq!(serde_json::to_value(result).unwrap()["linked"], false);
}

mod common;

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_first_push_and_retry_isolate_agent_git_config_and_hook() {
    isolated_publication(Scenario::Normal).await;
    isolated_publication(Scenario::PushRetry).await;
}
#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_reconciles_completed_pr_with_deleted_branch_and_closed_item() {
    isolated_publication(Scenario::Completed).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_retries_unsent_pr_claim_after_rotation() {
    isolated_publication(Scenario::RotateClaim).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_does_not_push_with_rotated_pat() {
    isolated_publication(Scenario::RotateGit).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_repairs_missing_link_after_restart() {
    isolated_publication(Scenario::RepairLink).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_rejects_conflicting_remote_branch_without_push() {
    isolated_publication(Scenario::BranchConflict).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_explicit_comment_is_delivered_after_workflow_is_disabled() {
    isolated_publication(Scenario::ExplicitComment).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_cancel_before_post_can_retry_after_restart() {
    isolated_publication(Scenario::CancelBeforePost).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_prefix_changes_during_rest_wait_prevent_post() {
    isolated_publication(Scenario::PrefixBeforePost).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_prefix_changes_during_link_validation_prevent_patch() {
    isolated_publication(Scenario::PrefixBeforePatch).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_current_title_prefix_race_prevents_push() {
    isolated_publication(Scenario::HistoricalPrefixBeforePush).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_current_title_prefix_race_prevents_post() {
    isolated_publication(Scenario::HistoricalPrefixBeforePost).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_current_title_prefix_race_prevents_patch() {
    isolated_publication(Scenario::HistoricalPrefixBeforePatch).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_dirty_tree_and_forbidden_actions_do_not_publish() {
    isolated_publication(Scenario::Dirty).await;
    for action in ["merge", "update_pr", "release", "bump_version"] {
        isolated_publication(Scenario::Forbidden(action)).await;
    }
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_existing_artifact_link_waits_for_pr_propagation() {
    isolated_publication(Scenario::ExistingLink).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_mapping_removed_or_dag_failed_prevents_publication() {
    isolated_publication(Scenario::RemovedMapping).await;
    isolated_publication(Scenario::FailedDag).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_prefix_changes_during_last_ref_read_prevent_push() {
    isolated_publication(Scenario::PrefixBeforePush).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_revalidates_remote_state_after_retry_after() {
    for scenario in [
        Scenario::ClosedDuringWait,
        Scenario::BranchDuringWait,
        Scenario::DefaultDuringWait,
    ] {
        isolated_publication(scenario).await;
    }
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_persists_first_pr_confirmation() {
    isolated_publication(Scenario::ReceiptFailure).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_preserves_post_pr_id_after_failed_confirmation() {
    isolated_publication(Scenario::PartialPr).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_preserves_get_pr_id_after_failed_confirmation() {
    isolated_publication(Scenario::GetPr).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_preserves_preexisting_pr_when_list_becomes_empty() {
    isolated_publication(Scenario::PreexistingPr).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_preserves_truncated_preexisting_pr_when_list_becomes_empty() {
    isolated_publication(Scenario::TruncatedPreexistingPr).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_preserves_preexisting_pr_without_id() {
    isolated_publication(Scenario::PreexistingPrWithoutId).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_preserves_preexisting_pr_without_repository() {
    isolated_publication(Scenario::PreexistingPrWithoutRepository).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_preserves_preexisting_pr_without_source_ref() {
    isolated_publication(Scenario::PreexistingPrWithoutSourceRef).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_preserves_preexisting_pr_with_malformed_source_ref() {
    isolated_publication(Scenario::PreexistingPrMalformedSourceRef).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_preserves_pr_from_inconsistent_list() {
    isolated_publication(Scenario::CandidateCountMismatch).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_requires_both_link_endpoints() {
    isolated_publication(Scenario::MissingArtifactLink).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_rejects_inconsistent_pr_list() {
    isolated_publication(Scenario::InconsistentPrList).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_revalidates_eligibility_before_push_after_wait() {
    isolated_publication(Scenario::ClosedBeforePush).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_revalidates_pr_during_link_confirmation() {
    isolated_publication(Scenario::AbandonedBeforePatch).await;
    isolated_publication(Scenario::AbandonedBeforeLinked).await;
}
#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_final_confirmation_revalidates_pr_after_wait() {
    isolated_publication(Scenario::AbandonedDuringFinalConfirmation).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_revalidates_removed_link_after_wait_and_recovers() {
    isolated_publication(Scenario::LinkRemovedDuringFinalConfirmation).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_direct_work_item_sanitizes_agent_context() {
    isolated_publication(Scenario::DirectSecret).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_renamed_repo_never_pushes_to_old_name() {
    isolated_publication(Scenario::RenamedRepository).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_reconciles_applied_push_after_lost_response_and_restart() {
    isolated_publication(Scenario::LostPush).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_rejects_renamed_destination_during_preparation() {
    isolated_publication(Scenario::RenamePreparation).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_bounds_repeated_rate_validation_and_recovers() {
    isolated_publication(Scenario::RateValidation).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_defers_link_under_repeated_retry_after_and_recovers() {
    isolated_publication(Scenario::RateLink).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_rejects_corrupt_bundle_and_missing_base() {
    isolated_publication(Scenario::CorruptBundle).await;
    isolated_publication(Scenario::MissingBase).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_stage_lifetime_tracks_remaining_owners() {
    isolated_publication(Scenario::StageOwners).await;
}

#[cfg(unix)]
#[tokio::test]
async fn azure_work_item_cancellation_drops_private_bare_and_recovers() {
    isolated_publication(Scenario::CancelDuringPrivate).await;
}

#[cfg(unix)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum Scenario {
    Normal,
    RenamePreparation,
    RateValidation,
    CancelDuringPrivate,
    RateLink,
    CorruptBundle,
    MissingBase,
    StageOwners,
    RenamedRepository,
    LostPush,
    ClosedDuringWait,
    BranchDuringWait,
    DefaultDuringWait,
    ReceiptFailure,
    PartialPr,
    GetPr,
    PreexistingPr,
    TruncatedPreexistingPr,
    PreexistingPrWithoutId,
    PreexistingPrWithoutRepository,
    PreexistingPrWithoutSourceRef,
    PreexistingPrMalformedSourceRef,
    InconsistentPrList,
    CandidateCountMismatch,
    MissingArtifactLink,
    ClosedBeforePush,
    AbandonedBeforePatch,
    AbandonedBeforeLinked,
    AbandonedDuringFinalConfirmation,
    LinkRemovedDuringFinalConfirmation,
    DirectSecret,
    PushRetry,
    Completed,
    RotateClaim,
    RotateGit,
    RepairLink,
    BranchConflict,
    ExplicitComment,
    CancelBeforePost,
    PrefixBeforePost,
    PrefixBeforePatch,
    PrefixBeforePush,
    HistoricalPrefixBeforePush,
    HistoricalPrefixBeforePost,
    HistoricalPrefixBeforePatch,
    Dirty,
    Forbidden(&'static str),
    ExistingLink,
    RemovedMapping,
    FailedDag,
}

#[cfg(unix)]
async fn isolated_publication(scenario: Scenario) {
    let fail_first = matches!(
        scenario,
        Scenario::PushRetry
            | Scenario::CorruptBundle
            | Scenario::MissingBase
            | Scenario::StageOwners
    );
    let broken_stage = matches!(scenario, Scenario::CorruptBundle | Scenario::MissingBase);
    let stage_owners = scenario == Scenario::StageOwners;
    let rate_validation = scenario == Scenario::RateValidation;
    let cancel_during_private = scenario == Scenario::CancelDuringPrivate;
    let rate_link = scenario == Scenario::RateLink;
    let rename_preparation = scenario == Scenario::RenamePreparation;
    let lost_push = scenario == Scenario::LostPush;
    let renamed = scenario == Scenario::RenamedRepository;
    let complete_after_create = scenario == Scenario::Completed;
    let rotate_claim = scenario == Scenario::RotateClaim;
    let rotate_git = scenario == Scenario::RotateGit;
    let repair_link = scenario == Scenario::RepairLink;
    let removed_link = scenario == Scenario::LinkRemovedDuringFinalConfirmation;
    let receipt_failure = scenario == Scenario::ReceiptFailure;
    let partial_pr = scenario == Scenario::PartialPr;
    let get_pr = scenario == Scenario::GetPr;
    let truncated_pr = scenario == Scenario::TruncatedPreexistingPr;
    let candidate_count = scenario == Scenario::CandidateCountMismatch;
    let missing_artifact = scenario == Scenario::MissingArtifactLink;
    let artifact_visible = Arc::new(std::sync::atomic::AtomicBool::new(!missing_artifact));
    let fixture_artifact = artifact_visible.clone();
    let no_pr_id = scenario == Scenario::PreexistingPrWithoutId;
    let no_pr_repository = scenario == Scenario::PreexistingPrWithoutRepository;
    let malformed_pr_source_ref = scenario == Scenario::PreexistingPrMalformedSourceRef;
    let no_pr_source_ref =
        scenario == Scenario::PreexistingPrWithoutSourceRef || malformed_pr_source_ref;
    let preexisting_pr = scenario == Scenario::PreexistingPr
        || truncated_pr
        || candidate_count
        || no_pr_id
        || no_pr_repository
        || no_pr_source_ref;
    let discovered_pr = get_pr || preexisting_pr;
    let inconsistent_list = scenario == Scenario::InconsistentPrList;
    let remote_change = matches!(
        scenario,
        Scenario::ClosedDuringWait | Scenario::BranchDuringWait | Scenario::DefaultDuringWait
    );
    let conflict = scenario == Scenario::BranchConflict;
    let explicit = scenario == Scenario::ExplicitComment;
    let cancel_before_post = scenario == Scenario::CancelBeforePost;
    let prefix_before_post = matches!(
        scenario,
        Scenario::PrefixBeforePost | Scenario::HistoricalPrefixBeforePost
    );
    let prefix_before_patch = matches!(
        scenario,
        Scenario::PrefixBeforePatch | Scenario::HistoricalPrefixBeforePatch
    );
    let prefix_before_push = matches!(
        scenario,
        Scenario::PrefixBeforePush | Scenario::HistoricalPrefixBeforePush
    );
    let historical = matches!(
        scenario,
        Scenario::HistoricalPrefixBeforePush
            | Scenario::HistoricalPrefixBeforePost
            | Scenario::HistoricalPrefixBeforePatch
    );
    let dirty = scenario == Scenario::Dirty;
    let forbidden = match scenario {
        Scenario::Forbidden(action) => action,
        _ => "",
    };
    let existing_link = scenario == Scenario::ExistingLink;
    let removed_mapping = scenario == Scenario::RemovedMapping;
    let failed_dag = scenario == Scenario::FailedDag;
    use factory_core::{Factory, Settings};
    use serde_json::{json, Value};
    use std::{
        os::unix::fs::PermissionsExt,
        path::Path,
        sync::{Arc, Mutex},
        time::Duration,
    };
    fn git(dir: &Path, args: &[&str]) -> String {
        let out = std::process::Command::new("git")
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().into()
    }
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("local");
    std::fs::create_dir(&local).unwrap();
    git(&local, &["init", "-b", "trunk"]);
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
    let remote = dir.path().join("remote.git");
    git(
        dir.path(),
        &[
            "clone",
            "--bare",
            local.to_str().unwrap(),
            remote.to_str().unwrap(),
        ],
    );
    let unauthorized = dir.path().join("unauthorized.git");
    git(
        dir.path(),
        &[
            "clone",
            "--bare",
            local.to_str().unwrap(),
            unauthorized.to_str().unwrap(),
        ],
    );
    let sentinel = dir.path().join("hook-ran");
    let hook_auth = dir.path().join("hook-saw-auth");
    let helper = dir.path().join("helper-ran");
    let config_log = dir.path().join("publication-config");
    let git_audit = dir.path().join("authenticated-git");
    let push_count = dir.path().join("push-count");
    let pushed = dir.path().join("authenticated-push");
    let wrapper = dir.path().join("git-wrapper");
    let fetched = dir.path().join("bare-fetched");
    let renamed_at = dir.path().join("renamed-at");
    let unauthorized_git = dir.path().join("unauthorized-git");
    let agent_runs = dir.path().join("agent-runs");
    let disabled = dir.path().join("disabled");
    let real_git = git(dir.path(), &["--exec-path"]);
    let executable = std::process::Command::new("which")
        .arg("git")
        .output()
        .unwrap();
    let executable = String::from_utf8_lossy(&executable.stdout)
        .trim()
        .to_owned();
    assert!(!real_git.is_empty());
    std::fs::write(
        &wrapper,
        format!(
            r#"#!/bin/bash
set -eu
args=()
for arg in "$@"; do
  if [[ "$arg" == "https://dev.azure.com/contoso/Project/_git/Repo" ]]; then
    if [[ -f '{renamed_at}' ]]; then touch '{unauthorized_git}'; arg='{unauthorized}'; else arg='{remote}'; fi
  elif [[ "$arg" == "https://dev.azure.com/contoso/Project/_git/Renamed"  ]]; then
    arg='{remote}'
  elif [[ "$arg" == *://* ]]; then
    exit 79
  fi
  args+=("$arg")
done
if [[ "$1" == 'fetch' && "$PWD" == */azure-git-*/bare && "$*" == *https://dev.azure.com/* ]] || [[ "$1" == 'push' ]]; then
  [[ "$GIT_CONFIG_VALUE_6" == 'Authorization: Basic OmZpeHR1cmUtcGF0' || "$GIT_CONFIG_VALUE_6" == 'Authorization: Basic OnJvdGF0ZWQ=' ]]
  [[ "$GIT_CONFIG_COUNT" == 7 ]]
  [[ "$GIT_CONFIG_KEY_4" == protocol.allow && "$GIT_CONFIG_KEY_5" == protocol.https.allow ]]
  [[ "$GIT_CONFIG_VALUE_4" == never && "$GIT_CONFIG_VALUE_5" == always ]]
  [[ "$GIT_CONFIG_KEY_6" == http.https://dev.azure.com/contoso/.extraheader ]]
  [[ "$GIT_CONFIG_NOSYSTEM" == 1 && -f "$GIT_CONFIG_GLOBAL" && -f "$GIT_CONFIG_SYSTEM" ]]
  [[ ! -s "$GIT_CONFIG_GLOBAL" && ! -s "$GIT_CONFIG_SYSTEM" ]]
  [[ "$*" != *fixture-pat* && "$*" != *rotated* ]]
  printf '%s|%s|%s|%s|auth=true\n' "$1" "$PWD" "$('{executable}' rev-parse --absolute-git-dir)" "$*" >> '{git_audit}'
  '{executable}' config --local --list >> '{config_log}'
  if [[ "$1" == fetch ]]; then touch '{fetched}'; fi
fi
if [[ "$1" == 'push' ]]; then
  [[ "$GIT_CONFIG_VALUE_6" == 'Authorization: Basic OmZpeHR1cmUtcGF0' || "$GIT_CONFIG_VALUE_6" == 'Authorization: Basic OnJvdGF0ZWQ=' ]]
  [[ "$*" != *fixture-pat* && "$*" != *rotated* ]]
  echo push >> '{push_count}'
  if [[ '{fail_first}' == 'true' && ! -f '{pushed}' ]]; then
    printf '%s' "$PWD" > '{pushed}'
    exit 77
  fi
  printf '%s' "$PWD" > '{pushed}'
  if [[ '{lost_push}' == 'true' ]]; then
    '{executable}' -c protocol.file.allow=always "${{args[@]}}"
    exit 78
  fi
fi
exec '{executable}' -c protocol.file.allow=always "${{args[@]}}"
"#,
            remote = remote.display(),
            git_audit=git_audit.display(),
            config_log=config_log.display(),
            push_count=push_count.display(),
            unauthorized=unauthorized.display(),
            renamed_at=renamed_at.display(),
            unauthorized_git=unauthorized_git.display(),
            lost_push=lost_push,
            pushed = pushed.display(),
            executable = executable,
            fail_first = fail_first,
            fetched = fetched.display()
        ),
    )
    .unwrap();
    let prompt_path = dir.path().join("prompt");
    let agent = dir.path().join("agent");
    let publication_body = if truncated_pr {
        "Changes ".repeat(80)
    } else {
        "Changes".into()
    };
    std::fs::write(&agent,format!(r#"#!/bin/sh
set -eu
cat > '{prompt_path}'
if [ '{failed_dag}' = true ] && [ -f '{agent_runs}' ]; then
  printf '%s' '{{"status":"failed","summary":"Downstream failed","artifacts":[],"data":{{}}}}' > "$AI_FACTORY_RESULT_PATH"
  exit 0
fi
echo run >> '{agent_runs}'
if [ '{removed_mapping}' = true ]; then
  while [ ! -f '{disabled}' ]; do sleep 0.02; done
fi
if [ '{explicit}' = true ]; then
  while [ ! -f '{disabled}' ]; do sleep 0.02; done
  printf '%s' '{{"status":"succeeded","summary":"Commented","artifacts":[],"data":{{"comment":"Fixture explicit comment"}}}}' > "$AI_FACTORY_RESULT_PATH"
  exit 0
fi
test -z "${{GH_TOKEN:-}}"
test -z "${{AZURE_DEVOPS_EXT_PAT:-}}"
test -z "${{GIT_CONFIG_VALUE_6:-}}"
# Move trunk in a separate clone after the workspace snapshot is fixed.
git -C '{local}' -c user.name=fixture -c user.email=fixture@example.test -c commit.gpgsign=false commit --allow-empty -m advance
git -C '{local}' push '{remote}' trunk
printf '%s' changed > file
git add file
git -c commit.gpgsign=false commit -m change
# Both default and explicitly configured hooks are executable.
if [ '{fail_first}' = true ]; then
  hook_dir=.git/hooks
else
  hook_dir=.git/hostile-hooks
  git config core.hooksPath "$PWD/$hook_dir"
fi
mkdir -p "$hook_dir"
printf '%s\n' '#!/bin/sh' 'touch "{sentinel}"' 'if [ "$GIT_CONFIG_VALUE_6" = "Authorization: Basic OmZpeHR1cmUtcGF0" ]; then touch "{hook_auth}"; fi' > "$hook_dir/pre-push"
chmod +x "$hook_dir/pre-push"
git config "url.{unauthorized}.insteadOf" '{remote}'
git config credential.helper '!touch "{helper}"; echo username=fixture'
printf '%s\n' '[credential]' 'helper = !touch "{helper}"' > .git/hostile-include
git config include.path "$PWD/.git/hostile-include"
if [ '{dirty}' = true ]; then echo dirty > untracked; fi
if [ -n '{forbidden}' ]; then
  printf '%s' '{{"status":"succeeded","summary":"Forbidden","artifacts":[],"data":{{"{forbidden}":{{}}}}}}' > "$AI_FACTORY_RESULT_PATH"
  exit 0
fi
printf '%s' '{{"status":"succeeded","summary":"Implemented","artifacts":[],"data":{{"publish":{{"title":"Fix","body":"{publication_body}"}}}}}}' > "$AI_FACTORY_RESULT_PATH"
"#,prompt_path=prompt_path.display(),sentinel=sentinel.display(),hook_auth=hook_auth.display(),helper=helper.display(),unauthorized=unauthorized.display(),fail_first=fail_first,local=local.display(),remote=remote.display(),agent_runs=agent_runs.display(),disabled=disabled.display(),explicit=explicit,dirty=dirty,forbidden=forbidden,removed_mapping=removed_mapping,failed_dag=failed_dag,publication_body=publication_body)).unwrap();
    for path in [&wrapper, &agent] {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let actor = "33333333-3333-4333-8333-333333333333";
    let project = "11111111-1111-4111-8111-111111111111";
    let repo = "22222222-2222-4222-8222-22222222222a";
    let repository = json!({"id":repo,"name":"Repo","defaultBranch":"refs/heads/trunk","project":{"id":project,"name":"Project"}});
    let mut item = json!({"id":17,"rev":1,"fields":{"System.TeamProject":"Project","System.CreatedBy":{"id":actor},"System.Title":"[AI] Fix bug","System.Description":"Body","System.WorkItemType":"Bug","System.State":"Ready"}});
    if existing_link {
        item["relations"] = json!([{"rel":"ArtifactLink","url":format!("vstfs:///Git/PullRequestId/{project}%2f{}%2f17",repo.to_uppercase())}]);
    }
    let propagation_reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let fixture_propagation = propagation_reads.clone();
    let pr = Arc::new(Mutex::new(None::<Value>));
    let created = pr.clone();
    let closed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let fixture_closed = closed.clone();
    let remote_fixture = remote.clone();
    let repository_fixture = repository.clone();
    let fixture_db = dir.path().join("app/factory.sqlite3");
    let fixture_fetched = fetched.clone();
    let fixture_renamed = renamed_at.clone();
    let limited = Arc::new(std::sync::atomic::AtomicBool::new(
        rate_validation || rate_link,
    ));
    let fixture_limited = limited.clone();
    let fixture_pushed = pushed.clone();
    let lost_read = std::sync::atomic::AtomicBool::new(false);
    let rotated = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let fixture_rotated = rotated.clone();
    let link = Arc::new(std::sync::atomic::AtomicBool::new(
        !repair_link
            && !missing_artifact
            && !prefix_before_patch
            && scenario != Scenario::AbandonedBeforePatch,
    ));
    let fixture_link = link.clone();
    let fail_link_once = Arc::new(std::sync::atomic::AtomicBool::new(repair_link));
    let fixture_fail_link = fail_link_once.clone();
    let receipt_reads = std::sync::atomic::AtomicUsize::new(0);
    let pr_posts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let fixture_posts = pr_posts.clone();
    let fail_confirmation = std::sync::atomic::AtomicBool::new(false);
    let link_reads = std::sync::atomic::AtomicUsize::new(0);
    let patched = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let fixture_patched = patched.clone();
    let comments = Arc::new(Mutex::new(Vec::new()));
    let fixture_comments = comments.clone();
    let waiting = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let fixture_waiting = waiting.clone();
    let listed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let fixture_listed = listed.clone();
    let (api,server)=common::azure_http::server(move |method,path,_,body| {
        let value=if path.contains("connectionData") {json!({"authenticatedUser":{"id":actor},"authorizedUser":{"id":actor}})}
        else if path.contains("/comments") {
            if method == "POST" {
                assert!(body["text"].as_str().unwrap().contains("Fixture explicit comment"));
                let row=json!({"commentId":77,"text":body["text"],"createdBy":{"id":actor}});
                fixture_comments.lock().unwrap().push(row.clone());
                row
            } else {json!({"comments":*fixture_comments.lock().unwrap()})}
        }
        else if path.contains("/wiql?"){if body["query"].as_str().unwrap().contains("> 0"){json!({"workItems":[{"id":17}]})}else{json!({"workItems":[]})}}
        else if path.contains("/workitemtypes/"){
            let response=json!({"value":[{"name":"Ready","category":if fixture_closed.load(std::sync::atomic::Ordering::SeqCst) {"Completed"} else {"Proposed"}}]});
            if prefix_before_patch && created.lock().unwrap().is_some() && !fixture_waiting.swap(true,std::sync::atomic::Ordering::SeqCst) {
                if !historical { return (200,response,Some(2)); }
                rusqlite::Connection::open(&fixture_db).unwrap().execute("UPDATE settings SET json=json_set(json,'$.source_connectors[0].issue_title_prefix','[AI] Fix') WHERE id=1",[]).unwrap();
            }
            response
        }
        else if path.contains("/wit/workitems/"){
            if method == "PATCH" {
                assert_eq!(body[0]["path"],"/rev");
                assert_eq!(body[1]["path"],"/relations/-");
                assert_eq!(body[1]["value"]["url"],format!("vstfs:///Git/PullRequestId/{project}%2F{repo}%2F17"));
                assert!(!fixture_link.swap(true,std::sync::atomic::Ordering::SeqCst));
                fixture_patched.fetch_add(1,std::sync::atomic::Ordering::SeqCst);
                return (0,Value::Null,None);
            }
            let mut current = item.clone();
            if created.lock().unwrap().is_some() && fixture_link.load(std::sync::atomic::Ordering::SeqCst) && fixture_artifact.load(std::sync::atomic::Ordering::SeqCst) {
                current["relations"] = json!([{"rel":"ArtifactLink","url":format!("vstfs:///Git/PullRequestId/{project}%2f{}%2f17",repo.to_uppercase())}]);
            }
            if historical && fixture_fetched.exists() {
                current["fields"]["System.Title"] = json!("[AI] Update");
            }
            current
        }
        else if path.contains("/refs?") {
            let url=reqwest::Url::parse(&format!("http://localhost{path}")).unwrap();
            let filter=url.query_pairs().find(|(k,_)|k=="filter").unwrap().1;
            let name=format!("refs/{filter}");
            if rename_preparation && name == "refs/heads/trunk" || renamed && fixture_fetched.exists() && name.starts_with("refs/heads/ai-factory/") { std::fs::write(&fixture_renamed, "renamed").unwrap(); }
            if cancel_during_private && fixture_fetched.exists() && name.starts_with("refs/heads/ai-factory/") && !fixture_waiting.swap(true,std::sync::atomic::Ordering::SeqCst) {
                return (200,json!({"value":[]}),Some(2));
            }
            if rate_validation && fixture_limited.load(std::sync::atomic::Ordering::SeqCst) && fixture_fetched.exists() && name.starts_with("refs/heads/ai-factory/") {
                return (200, json!({"value":[]}), Some(0));
            }
            if rotate_git && fixture_fetched.exists() && name.starts_with("refs/heads/ai-factory/") && !fixture_rotated.swap(true,std::sync::atomic::Ordering::SeqCst) {
                rusqlite::Connection::open(&fixture_db).unwrap().execute("UPDATE source_credential_refs SET reference='rotated-fixture-key' WHERE connector_id='a'",[]).unwrap();
            }
            if prefix_before_push && fixture_fetched.exists() && name.starts_with("refs/heads/ai-factory/") && !fixture_waiting.swap(true,std::sync::atomic::Ordering::SeqCst) {
                rusqlite::Connection::open(&fixture_db).unwrap().execute("UPDATE settings SET json=json_set(json,'$.source_connectors[0].issue_title_prefix',?1) WHERE id=1",[if historical {"[AI] Fix"} else {"[OTHER]"}]).unwrap();
            }
            if conflict && fixture_fetched.exists() && name.starts_with("refs/heads/ai-factory/") {
                git(&remote_fixture,&["update-ref",&name,"refs/heads/trunk"]);
            }
            if lost_push && fixture_pushed.exists() && name.starts_with("refs/heads/ai-factory/") && !lost_read.swap(true,std::sync::atomic::Ordering::SeqCst) {
                return (500,json!({}),None);
            }
            let output=std::process::Command::new("git").current_dir(&remote_fixture).args(["rev-parse","--verify",&name]).output().unwrap();
            if output.status.success(){
                let response=json!({"value":[{"name":name,"objectId":String::from_utf8_lossy(&output.stdout).trim()}]});
                if (cancel_before_post || prefix_before_post || remote_change) && name.starts_with("refs/heads/ai-factory/") && fixture_listed.load(std::sync::atomic::Ordering::SeqCst) && !fixture_waiting.swap(true,std::sync::atomic::Ordering::SeqCst) {
                    if prefix_before_post && historical {
                        rusqlite::Connection::open(&fixture_db).unwrap().execute("UPDATE settings SET json=json_set(json,'$.source_connectors[0].issue_title_prefix','[AI] Fix') WHERE id=1",[]).unwrap();
                        return (200,response,None);
                    }
                    if scenario == Scenario::ClosedDuringWait { fixture_closed.store(true,std::sync::atomic::Ordering::SeqCst); }
                    if scenario == Scenario::BranchDuringWait { git(&remote_fixture,&["update-ref",&name,"refs/heads/trunk"]); }
                    return (200,response,Some(2));
                }
                if scenario == Scenario::AbandonedDuringFinalConfirmation && name.starts_with("refs/heads/ai-factory/") && link_reads.load(std::sync::atomic::Ordering::SeqCst) >= 2 && !fixture_waiting.swap(true,std::sync::atomic::Ordering::SeqCst) {
                    created.lock().unwrap().as_mut().unwrap()["status"] = json!("abandoned");
                    return (200,response,Some(1));
                }
                response
            }else{
                if scenario == Scenario::ClosedBeforePush && fixture_fetched.exists() && name.starts_with("refs/heads/ai-factory/") && !fixture_waiting.swap(true,std::sync::atomic::Ordering::SeqCst) {
                    fixture_closed.store(true,std::sync::atomic::Ordering::SeqCst);
                    return (200,json!({"value":[]}),Some(1));
                }
                json!({"value":[]})
            }
        }
        else if path.contains("/pullrequests/17/workitems") || path.contains("/pullrequests/18/workitems") {
            let read = link_reads.fetch_add(1,std::sync::atomic::Ordering::SeqCst);
            if removed_link && read == 1 {
                assert!(fixture_link.swap(false,std::sync::atomic::Ordering::SeqCst));
                return (200,json!({"value":[{"id":"17"}]}),Some(1));
            }
            if matches!(scenario, Scenario::AbandonedBeforePatch | Scenario::AbandonedBeforeLinked) && !fixture_waiting.swap(true,std::sync::atomic::Ordering::SeqCst) {
                created.lock().unwrap().as_mut().unwrap()["status"] = json!("abandoned");
                return (200, json!({"value":if scenario == Scenario::AbandonedBeforeLinked {vec![json!({"id":"17"})]} else {vec![]}}), Some(1));
            }
            if rate_link && fixture_limited.load(std::sync::atomic::Ordering::SeqCst) {
                return (200,json!({"value":[{"id":"17"}]}),Some(1));
            }
            if receipt_failure && receipt_reads.fetch_add(1,std::sync::atomic::Ordering::SeqCst) == 1 { return (500,json!({}),None); }
            if existing_link && fixture_propagation.fetch_add(1,std::sync::atomic::Ordering::SeqCst) == 0 {return (200,json!({"value":[]}),None);}
            if fixture_fail_link.swap(false,std::sync::atomic::Ordering::SeqCst) { return (500, json!({}), None); }
            if fixture_link.load(std::sync::atomic::Ordering::SeqCst) {json!({"value":[{"id":"17"}]})} else {json!({"value":[]})}
        }
        else if path.contains("/pullrequests/17?") || path.contains("/pullrequests/18?"){
            if discovered_pr && !candidate_count && !no_pr_id && receipt_reads.fetch_add(1,std::sync::atomic::Ordering::SeqCst) == 0 {
                if preexisting_pr { return (500,json!({}),None); }
                fail_confirmation.store(true,std::sync::atomic::Ordering::SeqCst);
            }
            if partial_pr && receipt_reads.fetch_add(1,std::sync::atomic::Ordering::SeqCst) == 0 { return (500,json!({}),None); }
            if receipt_failure && receipt_reads.fetch_add(1,std::sync::atomic::Ordering::SeqCst) == 1 { return (500,json!({}),None); }
            created.lock().unwrap().clone().unwrap()
        }
        else if path.contains("/pullrequests?") {
            if method=="POST" {
                fixture_posts.fetch_add(1,std::sync::atomic::Ordering::SeqCst);
                assert_eq!(body["targetRefName"],"refs/heads/trunk");
                assert_eq!(body["workItemRefs"][0]["id"],"17");
                let row=json!({"pullRequestId":17,"repository":repository_fixture,"status":"active","sourceRefName":body["sourceRefName"],"targetRefName":body["targetRefName"],"description":body["description"],"createdBy":{"id":actor}});
                assert!(created.lock().unwrap().replace(row.clone()).is_none());
                if complete_after_create || get_pr { return (0, Value::Null, None); }
                row
            } else if path.contains("%24skip=0") {
                if (inconsistent_list || preexisting_pr) && !fixture_listed.swap(true,std::sync::atomic::Ordering::SeqCst) {
                    let raw: String = rusqlite::Connection::open(&fixture_db).unwrap().query_row("SELECT json FROM azure_issue_publications",[],|row|row.get(0)).unwrap();
                    let stage: Value = serde_json::from_str(&raw).unwrap();
                    let branch = format!("refs/heads/{}", stage["workspace"]["branch"].as_str().unwrap());
                    let row = json!({"pullRequestId":17,"repository":repository_fixture,"status":"active","sourceRefName":branch,"targetRefName":stage["workspace"]["base_ref"],"description":stage["description"],"createdBy":{"id":actor}});
                    assert!(created.lock().unwrap().replace(row).is_none());
                    if no_pr_id || no_pr_repository || no_pr_source_ref {
                        let mut partial = created.lock().unwrap().clone().unwrap();
                        partial.as_object_mut().unwrap().remove(if no_pr_id {
                            "pullRequestId"
                        } else if no_pr_source_ref {
                            "sourceRefName"
                        } else {
                            "repository"
                        });
                        if malformed_pr_source_ref {
                            partial["sourceRefName"] = json!("refs/heads/");
                        }
                        return (200,json!({"value":[partial]}),None);
                    }
                    if candidate_count {
                        return (200,json!({"count":2,"value":[created.lock().unwrap().clone().unwrap()]}),None);
                    }
                    if inconsistent_list {
                        return (200,json!({"count":1,"value":[]}),None);
                    }
                }
                fixture_listed.store(true,std::sync::atomic::Ordering::SeqCst);
                let mut rows = created.lock().unwrap().iter().cloned().collect::<Vec<_>>();
                if truncated_pr {
                    for row in &mut rows {
                        let description = row["description"].as_str().unwrap();
                        assert!(description.chars().count() > 400);
                        assert!(description.contains("AI Factory work item:"));
                        let truncated: String = description.chars().take(400).collect();
                        assert!(!truncated.contains("AI Factory work item:"));
                        row["description"] = json!(truncated);
                    }
                }
                if get_pr {
                    // This partial list row lacks repository identity. Only GET detail
                    // can establish the scoped receipt before the later repository read.
                    for row in &mut rows {
                        row.as_object_mut().unwrap().remove("repository");
                        row.as_object_mut().unwrap().remove("description");
                    }
                }
                json!({"value":rows})
            } else {
                fixture_listed.store(true,std::sync::atomic::Ordering::SeqCst);
                json!({"value":[]})
            }
        } else {
            if fail_confirmation.swap(false,std::sync::atomic::Ordering::SeqCst) {
                return (500,json!({}),None);
            }
            let mut repository = repository_fixture.clone();
            if fixture_renamed.exists() { repository["name"] = json!("Renamed"); }
            if fixture_limited.load(std::sync::atomic::Ordering::SeqCst)
                && (rate_validation && fixture_fetched.exists() || rate_link && created.lock().unwrap().is_some()) {
                return (200, repository, Some(0));
            }
            if scenario == Scenario::DefaultDuringWait && fixture_waiting.load(std::sync::atomic::Ordering::SeqCst) { repository["defaultBranch"] = json!("refs/heads/other"); }
            repository
        };
        (200,value,None)
    }).await;
    let creds = Arc::new(common::MemoryCredentials::default());
    let factory =
        Factory::open_with_provider_apis(dir.path().join("app"), &api, &api, creds.clone())
            .unwrap();
    let scope = json!({"project_id":project,"repository_id":repo});
    let mut settings:Settings=serde_json::from_value(json!({"source_connectors":[{"id":"a","label":"A","type":"azure_devops","account":actor,"token":"fixture-pat","azure_devops":{"organization":"contoso","repositories":[scope],"boards":[scope]}}]})).unwrap();
    settings.commands.git = wrapper.to_string_lossy().into();
    settings.commands.opencode = agent.to_string_lossy().into();
    settings.poll_interval_seconds = 3600;
    settings.issue_node_comments_enabled = false;
    for flow in &mut settings.flows {
        if flow.id == "new_issue" {
            if scenario == Scenario::Normal {
                let publication_prompt = flow
                    .nodes
                    .iter()
                    .find(|node| node.id == "publish")
                    .unwrap()
                    .prompt
                    .clone();
                flow.nodes[0].prompt = publication_prompt;
            }
            flow.nodes.truncate(1);
            flow.nodes[0].agent = "opencode".into();
            flow.nodes[0].depends_on.clear();
            if failed_dag {
                let mut downstream = flow.nodes[0].clone();
                downstream.id = "downstream".into();
                downstream.depends_on = vec![flow.nodes[0].id.clone()];
                flow.nodes.push(downstream);
            }
        } else {
            flow.enabled = false;
        }
    }
    if scenario == Scenario::DirectSecret {
        let mut other = settings.source_connectors[0].clone();
        other.id = "other".into();
        other.token = Some("secondary-secret".into());
        settings.source_connectors.push(other);
    }
    factory.save_settings(settings).unwrap();
    let factory = if scenario == Scenario::DirectSecret {
        // Exercise direct admission before any poll or agent loads the PAT.
        drop(factory);
        Factory::open_with_provider_apis(dir.path().join("app"), &api, &api, creds.clone()).unwrap()
    } else {
        factory
    };
    if scenario == Scenario::DirectSecret {
        let settings = factory.settings().unwrap();
        let source = &settings.source_connectors[0];
        let scope = &source.azure_devops.as_ref().unwrap().boards[0];
        let repository = json!({"id":repo,"name":"Repo","project":{"id":project,"name":"Project"}});
        let item = json!({"id":17,"rev":1,"fields":{"System.TeamProject":"Project","System.CreatedBy":{"id":actor},"System.Title":"[AI] Fix fixture-pat","System.Description":"Body fixture-pat secondary-secret","System.WorkItemType":"Bug","System.State":"Ready"}});
        let states = json!({"value":[{"name":"Ready","category":"Proposed"}]});
        let event = factory_core::context::factory::infrastructure::rest_clients::azure_devops::boards::candidate(source, scope, &repository, &item, &states).unwrap().unwrap();
        let id = factory.enqueue(event).unwrap().unwrap();
        assert_eq!(
            factory.run_detail(&id).unwrap().event.body,
            "Body [REDACTED] [REDACTED]"
        );
        let raw: String = rusqlite::Connection::open(dir.path().join("app/factory.sqlite3"))
            .unwrap()
            .query_row("SELECT event FROM runs WHERE id=?1", [&id], |row| {
                row.get(0)
            })
            .unwrap();
        assert!(!raw.contains("fixture-pat") && !raw.contains("secondary-secret"));
    } else {
        factory.poll_now().await.unwrap();
    }
    let db_path = dir.path().join("app/factory.sqlite3");
    if rotate_claim || rotate_git {
        use factory_core::Credentials;
        creds.set("rotated-fixture-key", "rotated").unwrap();
    }
    if rotate_claim {
        rusqlite::Connection::open(&db_path).unwrap().execute_batch(
            "CREATE TRIGGER rotate_pr AFTER UPDATE ON azure_issue_publications WHEN json_extract(NEW.json,'$.state')='PrSending' BEGIN UPDATE source_credential_refs SET reference='rotated-fixture-key' WHERE connector_id='a'; END;"
        ).unwrap();
    }
    factory.start();
    if explicit || removed_mapping {
        tokio::time::timeout(Duration::from_secs(5), async {
            while !agent_runs.exists() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        let mut settings = factory.settings().unwrap();
        if removed_mapping {
            settings.source_connectors[0]
                .azure_devops
                .as_mut()
                .unwrap()
                .boards
                .clear();
        } else {
            settings
                .flows
                .iter_mut()
                .find(|f| f.id == "new_issue")
                .unwrap()
                .enabled = false;
        }
        factory.save_settings(settings).unwrap();
        std::fs::write(&disabled, "disabled").unwrap();
    }
    if cancel_before_post
        || cancel_during_private
        || !historical && (prefix_before_post || prefix_before_patch)
    {
        tokio::time::timeout(Duration::from_secs(10), async {
            while !waiting.load(std::sync::atomic::Ordering::SeqCst) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        // Wait until the response's Retry-After is durably recorded.
        let db = rusqlite::Connection::open(&db_path).unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let exists: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM observations WHERE key=?1 AND julianday(json_extract(json,'$.resume_at'))>julianday('now'))", [format!("azure-rate-limit:contoso:{actor}")], |r|r.get(0)).unwrap();
                if exists { break; }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }).await.unwrap();
        assert_eq!(pr.lock().unwrap().is_some(), prefix_before_patch);
        if cancel_during_private {
            assert!(std::fs::read_dir(dir.path().join("app"))
                .unwrap()
                .filter_map(Result::ok)
                .any(|entry| entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("azure-git-")));
        }
        if cancel_before_post || cancel_during_private {
            factory
                .cancel(&factory.snapshot().unwrap().runs[0].id)
                .unwrap();
        } else {
            let mut changed = factory.settings().unwrap();
            changed.source_connectors[0].issue_title_prefix = "[OTHER]".into();
            factory.save_settings(changed).unwrap();
        }
    }
    let result = tokio::time::timeout(Duration::from_secs(15), async {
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
    let app = dir.path().join("app");
    let private_dirs = || {
        std::fs::read_dir(&app)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("azure-git-")
            })
            .count()
    };
    assert_eq!(
        private_dirs(),
        0,
        "private directory survived worker termination"
    );
    if rename_preparation {
        assert_eq!(run.status, "failed", "{:?}", run.error);
        assert!(run
            .error
            .as_deref()
            .unwrap()
            .contains("destination changed"));
        assert!(!agent_runs.exists() && !unauthorized_git.exists());
        assert!(!pushed.exists() && pr.lock().unwrap().is_none());
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
        return;
    }
    if rate_validation {
        assert_eq!(run.status, "failed", "{:?}", run.error);
        assert!(run.error.as_deref().unwrap().contains("retry later"));
        assert!(!pushed.exists() && pr.lock().unwrap().is_none());
        limited.store(false, std::sync::atomic::Ordering::SeqCst);
    }
    if prefix_before_post || prefix_before_patch || prefix_before_push {
        assert!(
            waiting.load(std::sync::atomic::Ordering::SeqCst),
            "prefix race was not exercised"
        );
    }
    // Assert real effects even when publication fails before producing a receipt.
    let unauthorized_refs = git(
        &unauthorized,
        &[
            "for-each-ref",
            "--format=%(refname)",
            "refs/heads/ai-factory",
        ],
    );
    let (hook_ran, hook_saw_auth, helper_ran) =
        (sentinel.exists(), hook_auth.exists(), helper.exists());
    assert!(
        !hook_ran && !hook_saw_auth && !helper_ran && unauthorized_refs.is_empty(),
        "hostile Git effects: hook_ran={hook_ran}, hook_saw_auth={hook_saw_auth}, helper_ran={helper_ran}, unauthorized_refs={unauthorized_refs}"
    );
    if prefix_before_post || cancel_before_post || remote_change {
        let state: String = rusqlite::Connection::open(&db_path)
            .unwrap()
            .query_row(
                "SELECT json_extract(json,'$.state') FROM azure_issue_publications",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(state, "BranchConfirmed");
        assert!(pr.lock().unwrap().is_none());
    }
    if prefix_before_post || prefix_before_patch || remote_change {
        assert_eq!(run.status, "failed", "{:?}", run.error);
        assert_eq!(pr.lock().unwrap().is_some(), prefix_before_patch);
        assert_eq!(patched.load(std::sync::atomic::Ordering::SeqCst), 0);
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
        return;
    }
    if matches!(
        scenario,
        Scenario::AbandonedBeforePatch
            | Scenario::AbandonedBeforeLinked
            | Scenario::AbandonedDuringFinalConfirmation
    ) {
        assert_eq!(run.status, "failed", "{:?}", run.error);
        assert_eq!(patched.load(std::sync::atomic::Ordering::SeqCst), 0);
        let factory_core::RunView::Available { detail } = factory.run_view(&run.id).unwrap() else {
            panic!("missing run")
        };
        let receipt = detail.azure_published_pr.unwrap();
        assert_eq!(receipt.number, 17);
        assert!(!receipt.linked);
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
        return;
    }
    if dirty
        || !forbidden.is_empty()
        || removed_mapping
        || failed_dag
        || prefix_before_push
        || renamed
        || scenario == Scenario::ClosedBeforePush
    {
        assert_eq!(run.status, "failed", "{:?}", run.error);
        let detail = factory.run_detail(&run.id).unwrap();
        if dirty {
            assert!(run
                .error
                .as_deref()
                .is_some_and(|e| e.contains("clean working tree")));
        }
        if !forbidden.is_empty() {
            assert!(detail.nodes.iter().any(|n| n
                .error
                .as_deref()
                .is_some_and(|e| e.contains("Invalid Azure Work Item action"))));
        }
        if failed_dag {
            assert!(detail
                .nodes
                .iter()
                .any(|n| n.id == "downstream" && n.status == "failed"));
        }
        assert!(
            git(
                &unauthorized,
                &[
                    "for-each-ref",
                    "--format=%(refname)",
                    "refs/heads/ai-factory"
                ]
            )
            .is_empty(),
            "unauthorized destination received commits"
        );
        assert!(!pushed.exists());
        assert!(pr.lock().unwrap().is_none());
        assert_eq!(patched.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert!(git(
            &remote,
            &[
                "for-each-ref",
                "--format=%(refname)",
                "refs/heads/ai-factory"
            ]
        )
        .is_empty());
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
        return;
    }
    if explicit || conflict {
        assert_eq!(
            run.status,
            if explicit { "succeeded" } else { "failed" },
            "{:?}",
            run.error
        );
        assert!(pr.lock().unwrap().is_none());
        assert!(!pushed.exists());
        assert_eq!(comments.lock().unwrap().len(), usize::from(explicit));
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
        return;
    }
    let factory = if fail_first
        || lost_push
        || rate_validation
        || rate_link
        || cancel_during_private
        || complete_after_create
        || rotate_claim
        || rotate_git
        || repair_link
        || removed_link
        || missing_artifact
        || receipt_failure
        || partial_pr
        || discovered_pr
        || inconsistent_list
        || cancel_before_post
    {
        assert_eq!(
            run.status,
            if cancel_before_post || cancel_during_private {
                "cancelled"
            } else {
                "failed"
            },
            "{:?}",
            run.error
        );
        assert_eq!(
            pushed.exists(),
            !rotate_git && !rate_validation && !cancel_during_private
        );
        let first = std::fs::read_to_string(&pushed).unwrap_or_default();
        if inconsistent_list {
            assert!(pr.lock().unwrap().is_some());
        }
        if preexisting_pr {
            let detail = factory.run_detail(&run.id).unwrap();
            assert!(detail.azure_published_pr.is_none());
            let (expected, state): (Option<i64>, String) = rusqlite::Connection::open(&db_path).unwrap().query_row("SELECT json_extract(json,'$.expected_pr_number'), json_extract(json,'$.state') FROM azure_issue_publications", [], |row| Ok((row.get(0)?,row.get(1)?))).unwrap();
            assert_eq!(expected, if no_pr_id { None } else { Some(17) });
            assert_eq!(state, "PrSending");
            assert_eq!(pr_posts.load(std::sync::atomic::Ordering::SeqCst), 0);
            assert_eq!(patched.load(std::sync::atomic::Ordering::SeqCst), 0);
        }
        if partial_pr {
            let factory_core::RunView::Available { detail } = factory.run_view(&run.id).unwrap()
            else {
                panic!("missing run")
            };
            assert!(detail.azure_published_pr.is_none());
            pr.lock().unwrap().as_mut().unwrap()["pullRequestId"] = json!(18);
        }
        if fail_first || lost_push {
            let bundle: Vec<u8> = rusqlite::Connection::open(&db_path)
                .unwrap()
                .query_row("SELECT bundle FROM azure_issue_publications", [], |row| {
                    row.get(0)
                })
                .unwrap();
            assert!(!bundle
                .windows("fixture-pat".len())
                .any(|window| window == b"fixture-pat"));
            assert!(!bundle
                .windows("OmZpeHR1cmUtcGF0".len())
                .any(|window| window == b"OmZpeHR1cmUtcGF0"));
        }
        if rotate_git {
            assert!(run.error.as_ref().unwrap().contains("credential"));
            assert!(pr.lock().unwrap().is_none());
        }
        if rate_link {
            assert!(run.error.as_deref().unwrap().contains("retry later"));
            limited.store(false, std::sync::atomic::Ordering::SeqCst);
        }
        if repair_link || removed_link || receipt_failure || rate_link || missing_artifact {
            let factory_core::RunView::Available { detail } = factory.run_view(&run.id).unwrap()
            else {
                panic!("missing run")
            };
            let receipt = detail.azure_published_pr.unwrap();
            assert!(!receipt.linked);
            assert_eq!(receipt.number, 17);
            if removed_link || rate_link || missing_artifact {
                let (state, bundle): (i64, Vec<u8>) = rusqlite::Connection::open(&db_path).unwrap().query_row(
                    "SELECT json_extract(json,'$.state.PrConfirmed.number'), bundle FROM azure_issue_publications", [], |row| Ok((row.get(0)?,row.get(1)?))).unwrap();
                assert_eq!(state, 17);
                assert!(!bundle.is_empty());
                assert_eq!(
                    patched.load(std::sync::atomic::Ordering::SeqCst),
                    usize::from(missing_artifact)
                );
                if missing_artifact {
                    assert_eq!(pr_posts.load(std::sync::atomic::Ordering::SeqCst), 1);
                }
            }
            let branch = pr.lock().unwrap().as_ref().unwrap()["sourceRefName"]
                .as_str()
                .unwrap()
                .to_owned();
            assert_eq!(receipt.head_sha, git(&remote, &["rev-parse", &branch]));
        }
        if lost_push {
            assert!(
                run.error
                    .as_deref()
                    .is_some_and(|error| error.contains("HTTP 500")),
                "{:?}",
                run.error
            );
            let raw: String = rusqlite::Connection::open(&db_path)
                .unwrap()
                .query_row("SELECT json FROM azure_issue_publications", [], |row| {
                    row.get(0)
                })
                .unwrap();
            let stage: Value = serde_json::from_str(&raw).unwrap();
            assert_eq!(stage["state"], "Staged");
            let branch = format!(
                "refs/heads/{}",
                stage["workspace"]["branch"].as_str().unwrap()
            );
            assert_eq!(
                git(&remote, &["rev-parse", &branch]),
                stage["head_sha"].as_str().unwrap()
            );
            assert!(pr.lock().unwrap().is_none());
        }
        if fail_first && !broken_stage {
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
                    "--allow-empty",
                    "-m",
                    "advance again",
                ],
            );
            git(&local, &["push", remote.to_str().unwrap(), "trunk"]);
        }
        if complete_after_create {
            let mut rows = pr.lock().unwrap();
            let row = rows.as_mut().unwrap();
            let branch = row["sourceRefName"].as_str().unwrap().to_owned();
            row["lastMergeSourceCommit"] =
                json!({"commitId":git(&remote,&["rev-parse",&branch]).to_ascii_uppercase()});
            std::fs::write(&renamed_at, "renamed").unwrap();
            row["status"] = json!("completed");
            git(&remote, &["update-ref", "-d", &branch]);
            closed.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        if rotate_claim {
            assert!(pr.lock().unwrap().is_none());
            rusqlite::Connection::open(&db_path)
                .unwrap()
                .execute_batch("DROP TRIGGER rotate_pr")
                .unwrap();
        }
        let db = rusqlite::Connection::open(&db_path).unwrap();
        let event_id: String = db
            .query_row("SELECT event_id FROM azure_issue_publications", [], |row| {
                row.get(0)
            })
            .unwrap();
        let staged_bundle: Option<Vec<u8>> = db
            .query_row("SELECT bundle FROM azure_issue_publications", [], |row| {
                row.get(0)
            })
            .unwrap();
        if scenario == Scenario::CorruptBundle {
            db.execute("UPDATE azure_issue_publications SET bundle=X'000102'", [])
                .unwrap();
        }
        if scenario == Scenario::MissingBase {
            git(&local, &["checkout", "--orphan", "unrelated"]);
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
                    "--allow-empty",
                    "-m",
                    "unrelated",
                ],
            );
            git(
                &local,
                &["push", "--force", remote.to_str().unwrap(), "HEAD:trunk"],
            );
            git(&remote, &["reflog", "expire", "--expire=now", "--all"]);
            git(&remote, &["gc", "--prune=now"]);
            let base: String = db.query_row("SELECT json_extract(json,'$.workspace.base_sha') FROM azure_issue_publications", [], |row| row.get(0)).unwrap();
            let missing = std::process::Command::new("git")
                .current_dir(&remote)
                .args(["cat-file", "-e", &format!("{base}^{{commit}}")])
                .output()
                .unwrap();
            assert!(!missing.status.success(), "fixture retained staged base");
        }
        if stage_owners || broken_stage {
            let orphan = app.join(format!("azure-git-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(orphan.join("bare")).unwrap();
            assert!(
                Factory::open_with_provider_apis(app.clone(), &api, &api, creds.clone()).is_err()
            );
            assert!(
                orphan.exists(),
                "second opener cleaned live private data without lock"
            );
        }
        drop(factory);
        artifact_visible.store(true, std::sync::atomic::Ordering::SeqCst);
        let reopened =
            Factory::open_with_provider_apis(dir.path().join("app"), &api, &api, creds.clone())
                .unwrap();
        let mut saved_pr = None;
        if preexisting_pr {
            saved_pr = pr.lock().unwrap().take();
            assert!(saved_pr.is_some());
        }
        let retry = reopened.retry(&run.id).unwrap();
        if stage_owners || broken_stage {
            assert_eq!(
                private_dirs(),
                0,
                "abandoned private directory survived reopen"
            );
            if stage_owners {
                let exists: bool = db
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM observations WHERE key=?1)",
                        [format!("azure-issue-workspace:{}", run.id)],
                        |row| row.get(0),
                    )
                    .unwrap();
                assert!(exists, "initial owner has no workspace observation");
                let metadata: String = db
                    .query_row("SELECT json FROM azure_issue_publications", [], |row| {
                        row.get(0)
                    })
                    .unwrap();
                reopened.delete_run(&run.id).unwrap();
                let retained_metadata: String = db
                    .query_row("SELECT json FROM azure_issue_publications", [], |row| {
                        row.get(0)
                    })
                    .unwrap();
                assert_eq!(metadata, retained_metadata);
                let retained: Option<Vec<u8>> = db
                    .query_row("SELECT bundle FROM azure_issue_publications", [], |row| {
                        row.get(0)
                    })
                    .unwrap();
                assert_eq!(retained, staged_bundle);
                let exists: bool = db
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM observations WHERE key=?1)",
                        [format!("azure-issue-workspace:{}", run.id)],
                        |row| row.get(0),
                    )
                    .unwrap();
                assert!(!exists);
            }
        }
        reopened.start();
        run = tokio::time::timeout(Duration::from_secs(15), async {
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
        let reopened = if discovered_pr {
            assert_eq!(run.status, "failed", "{:?}", run.error);
            let detail = reopened.run_detail(&run.id).unwrap();
            assert!(detail.azure_published_pr.is_none());
            if get_pr {
                pr.lock().unwrap().as_mut().unwrap()["pullRequestId"] = json!(18);
                reopened.shutdown().await;
                drop(reopened);
                let reopened =
                    Factory::open_with_provider_apis(app.clone(), &api, &api, creds.clone())
                        .unwrap();
                let retry = reopened.retry(&run.id).unwrap();
                reopened.start();
                run = tokio::time::timeout(Duration::from_secs(15), async {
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
                assert_eq!(run.status, "failed", "{:?}", run.error);
                assert!(reopened
                    .run_detail(&run.id)
                    .unwrap()
                    .azure_published_pr
                    .is_none());
                pr.lock().unwrap().as_mut().unwrap()["pullRequestId"] = json!(17);
                reopened
            } else {
                assert_eq!(pr_posts.load(std::sync::atomic::Ordering::SeqCst), 0);
                assert_eq!(patched.load(std::sync::atomic::Ordering::SeqCst), 0);
                *pr.lock().unwrap() = saved_pr;
                reopened
            }
        } else {
            reopened
        };
        if discovered_pr {
            let (expected, state): (Option<i64>, String) = db.query_row("SELECT json_extract(json,'$.expected_pr_number'), json_extract(json,'$.state') FROM azure_issue_publications", [], |row| Ok((row.get(0)?,row.get(1)?))).unwrap();
            assert_eq!(expected, if no_pr_id { None } else { Some(17) });
            assert_eq!(state, "PrSending");
            assert_eq!(
                pr_posts.load(std::sync::atomic::Ordering::SeqCst),
                usize::from(get_pr)
            );
            let retry = reopened.retry(&run.id).unwrap();
            run = tokio::time::timeout(Duration::from_secs(15), async {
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
        }
        if partial_pr {
            assert_eq!(run.status, "failed", "{:?}", run.error);
            let factory_core::RunView::Available { detail } = reopened.run_view(&run.id).unwrap()
            else {
                panic!("missing run")
            };
            assert!(detail.azure_published_pr.is_none());
            let expected: i64 = db.query_row("SELECT json_extract(json,'$.expected_pr_number') FROM azure_issue_publications", [], |row| row.get(0)).unwrap();
            assert_eq!(expected, 17);
            pr.lock().unwrap().as_mut().unwrap()["pullRequestId"] = json!(17);
            let retry = reopened.retry(&run.id).unwrap();
            run = tokio::time::timeout(Duration::from_secs(15), async {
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
        }
        reopened.shutdown().await;
        if broken_stage {
            assert_eq!(run.status, "failed", "{:?}", run.error);
            if scenario == Scenario::CorruptBundle {
                assert!(run
                    .error
                    .as_deref()
                    .unwrap()
                    .contains("bundle digest mismatch"));
            } else {
                assert!(run.error.as_deref().unwrap().contains("Azure Git failed"));
            }
            assert_eq!(private_dirs(), 0);
            assert_eq!(
                std::fs::read_to_string(&push_count)
                    .unwrap()
                    .lines()
                    .count(),
                1
            );
            assert_eq!(
                std::fs::read_to_string(&agent_runs)
                    .unwrap()
                    .lines()
                    .count(),
                1
            );
            assert!(pr.lock().unwrap().is_none());
            assert_eq!(patched.load(std::sync::atomic::Ordering::SeqCst), 0);
            assert!(git(
                &remote,
                &[
                    "for-each-ref",
                    "--format=%(refname)",
                    "refs/heads/ai-factory"
                ]
            )
            .is_empty());
            assert!(git(
                &unauthorized,
                &[
                    "for-each-ref",
                    "--format=%(refname)",
                    "refs/heads/ai-factory"
                ]
            )
            .is_empty());
            let first: String = db
                .query_row(
                    "SELECT id FROM runs WHERE event_id=?1 AND id<>?2",
                    rusqlite::params![event_id, run.id],
                    |row| row.get(0),
                )
                .unwrap();
            let last_metadata: String = db
                .query_row("SELECT json FROM azure_issue_publications", [], |row| {
                    row.get(0)
                })
                .unwrap();
            let before: Vec<u8> = db
                .query_row("SELECT bundle FROM azure_issue_publications", [], |row| {
                    row.get(0)
                })
                .unwrap();
            reopened.delete_run(&first).unwrap();
            let retained_metadata: String = db
                .query_row("SELECT json FROM azure_issue_publications", [], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(retained_metadata, last_metadata);
            let retained: Vec<u8> = db
                .query_row("SELECT bundle FROM azure_issue_publications", [], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(before, retained);
            reopened.delete_run(&run.id).unwrap();
            drop(reopened);
            let reopened =
                Factory::open_with_provider_apis(app.clone(), &api, &api, creds.clone()).unwrap();
            let (raw, bundle): (String, Option<Vec<u8>>) = db
                .query_row(
                    "SELECT json,bundle FROM azure_issue_publications",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .unwrap();
            assert!(bundle.is_none());
            let before: Value = serde_json::from_str(&last_metadata).unwrap();
            let after: Value = serde_json::from_str(&raw).unwrap();
            assert!(before["flow"].is_object());
            assert!(before["result"].is_object());
            assert!(after["flow"].is_null());
            assert!(after["result"].is_null());
            assert_eq!(after["title"], "");
            assert_eq!(after["description"], "");
            for field in [
                "state",
                "identity",
                "head_sha",
                "bundle_sha256",
                "event_id",
                "expected_pr_number",
            ] {
                assert_eq!(before[field], after[field], "{field}");
            }
            assert_eq!(after["state"], "Staged");
            let consumed: bool = db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM observations WHERE key=?1)",
                    [format!("azure-consumed:{event_id}")],
                    |row| row.get(0),
                )
                .unwrap();
            assert!(consumed);
            let count: i64 = db
                .query_row(
                    "SELECT COUNT(*) FROM observations WHERE key LIKE 'azure-issue-workspace:%'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(count, 0);
            reopened.poll_now().await.unwrap();
            assert!(reopened.snapshot().unwrap().runs.is_empty());
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
        if lost_push || preexisting_pr {
            assert_eq!(
                first,
                std::fs::read_to_string(&pushed).unwrap(),
                "push repeated after receipt recovery"
            );
        }
        if fail_first {
            assert_ne!(first, std::fs::read_to_string(&pushed).unwrap());
        }
        assert_eq!(run.status, "succeeded", "{:?}", run.error);
        let reused = reopened.run_detail(&run.id).unwrap();
        assert!(reused.nodes[0].result.as_ref().unwrap()["summary"]
            .as_str()
            .unwrap()
            .contains("Resumed publication"));
        reopened
    } else {
        factory
    };
    let detail = factory.run_detail(&run.id).unwrap();
    let logs = factory
        .logs(&run.id, &detail.nodes[0].id, 0)
        .map(|log| log.text)
        .unwrap_or_default();
    assert_eq!(run.status, "succeeded", "{:?}\n{logs}", run.error);
    assert!(!logs.contains("fixture-pat") && !logs.contains("OmZpeHR1cmUtcGF0"));
    if scenario == Scenario::DirectSecret {
        let prompt = std::fs::read_to_string(&prompt_path).unwrap();
        assert!(!prompt.contains("fixture-pat") && !prompt.contains("secondary-secret"));
        assert!(prompt.contains("Body [REDACTED]"));
    }
    if scenario == Scenario::Normal {
        let prompt = std::fs::read_to_string(&prompt_path).unwrap();
        assert!(!prompt.contains("body must include Closes #"));
        assert!(!prompt.contains("current default branch through GitHub"));
        assert!(prompt.contains("Closes #<issue number> is optional"));
        assert!(prompt.contains("Factory verifies the native Work Item link"));
    }
    assert!(!sentinel.exists());
    assert!(!hook_auth.exists());
    assert!(!helper.exists());
    assert!(pushed.exists());
    let audit = std::fs::read_to_string(&git_audit).unwrap();
    for row in audit.lines() {
        let fields: Vec<_> = row.split('|').collect();
        assert!(
            fields[1].contains("/azure-git-") && fields[1].ends_with("/bare"),
            "{row}"
        );
        assert!(!Path::new(fields[1]).exists(), "private directory retained");
        assert_eq!(
            fields[1], fields[2],
            "authenticated Git directory differs from private bare cwd"
        );
        assert!(
            fields[3].contains("https://dev.azure.com/contoso/Project/_git/Repo"),
            "{row}"
        );
        assert_eq!(fields[4], "auth=true");
    }
    let config = std::fs::read_to_string(&config_log).unwrap();
    for key in [
        "include.",
        "url.",
        "credential.",
        "core.hookspath",
        "extraheader",
    ] {
        assert!(
            !config.to_ascii_lowercase().contains(key),
            "{key} in private config"
        );
    }
    let pushes = std::fs::read_to_string(&push_count).unwrap();
    assert_eq!(pushes.lines().count(), if fail_first { 2 } else { 1 });
    if lost_push {
        assert_eq!(
            audit
                .lines()
                .filter(|row| row.starts_with("fetch|"))
                .count(),
            1
        );
    }
    assert!(git(
        &unauthorized,
        &[
            "for-each-ref",
            "--format=%(refname)",
            "refs/heads/ai-factory"
        ]
    )
    .is_empty());

    let factory_core::RunView::Available { detail } = factory.run_view(&run.id).unwrap() else {
        panic!("missing run")
    };
    let linked = detail.azure_published_pr.unwrap();
    assert!(linked.linked);
    assert_eq!(linked.number, 17);
    if discovered_pr {
        assert_eq!(
            pr_posts.load(std::sync::atomic::Ordering::SeqCst),
            usize::from(get_pr)
        );
    }
    if missing_artifact {
        assert_eq!(pr_posts.load(std::sync::atomic::Ordering::SeqCst), 1);
    }
    let branch = pr.lock().unwrap().as_ref().unwrap()["sourceRefName"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        std::fs::read_to_string(&agent_runs)
            .unwrap()
            .lines()
            .count(),
        1
    );
    assert_eq!(
        patched.load(std::sync::atomic::Ordering::SeqCst),
        usize::from(repair_link || removed_link || missing_artifact)
    );
    if complete_after_create {
        assert_eq!(
            pr.lock().unwrap().as_ref().unwrap()["lastMergeSourceCommit"]["commitId"]
                .as_str()
                .unwrap()
                .to_ascii_lowercase(),
            linked.head_sha
        );
    } else {
        assert_eq!(git(&remote, &["rev-parse", &branch]), linked.head_sha);
    }
    if stage_owners {
        let db = rusqlite::Connection::open(&db_path).unwrap();
        let raw: String = db
            .query_row("SELECT json FROM azure_issue_publications", [], |row| {
                row.get(0)
            })
            .unwrap();
        let before: Value = serde_json::from_str(&raw).unwrap();
        assert!(before["flow"].is_object());
        assert!(before["result"].is_object());
        factory.shutdown().await;
        factory.delete_run(&run.id).unwrap();
        let (raw, bundle): (String, Option<Vec<u8>>) = db
            .query_row(
                "SELECT json,bundle FROM azure_issue_publications",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        let after: Value = serde_json::from_str(&raw).unwrap();
        assert!(bundle.is_none());
        assert!(after["flow"].is_null());
        assert!(after["result"].is_null());
        assert_eq!(after["title"], "");
        assert_eq!(after["description"], "");
        for field in [
            "state",
            "identity",
            "head_sha",
            "pr_url",
            "expected_pr_number",
        ] {
            assert_eq!(before[field], after[field], "{field}");
        }
        let consumed: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM observations WHERE key=?1)",
                [format!(
                    "azure-consumed:{}",
                    before["event_id"].as_str().unwrap()
                )],
                |row| row.get(0),
            )
            .unwrap();
        assert!(consumed);
    }
    if complete_after_create {
        assert_eq!(
            linked.url,
            "https://dev.azure.com/contoso/Project/_git/Renamed/pullrequest/17"
        );
        drop(factory);
        let reopened =
            Factory::open_with_provider_apis(dir.path().join("app"), &api, &api, creds.clone())
                .unwrap();
        assert_eq!(
            reopened
                .run_detail(&run.id)
                .unwrap()
                .azure_published_pr
                .unwrap()
                .url,
            linked.url
        );
        reopened.start();
        let mut previous = run.id.clone();
        for expected in ["succeeded", "failed"] {
            if expected == "failed" {
                link.store(false, std::sync::atomic::Ordering::SeqCst);
            }
            let retry = reopened.retry(&previous).unwrap();
            let recovered = tokio::time::timeout(Duration::from_secs(10), async {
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
            assert_eq!(recovered.status, expected, "{:?}", recovered.error);
            previous = retry;
        }
        reopened.shutdown().await;
        assert_eq!(
            std::fs::read_to_string(&agent_runs)
                .unwrap()
                .lines()
                .count(),
            1
        );
    }
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
}
