use factory_core::context::factory::infrastructure::rest_clients::azure_devops::boards::candidate;
use factory_core::{AzureRepositoryScope, SourceConnector};
use serde_json::json;

#[test]
fn azure_boards_requires_creator_prefix_and_active_state_category() {
    let actor = "33333333-3333-4333-8333-333333333333";
    let project = "11111111-1111-4111-8111-111111111111";
    let repo = "22222222-2222-4222-8222-222222222222";
    let scope = AzureRepositoryScope {
        project_id: project.into(),
        repository_id: repo.into(),
    };
    let source: SourceConnector = serde_json::from_value(json!({"id":"azure","label":"Azure","type":"azure_devops","account":actor,"azure_devops":{"organization":"contoso","repositories":[scope],"boards":[scope]}})).unwrap();
    let repository =
        json!({"id":repo,"name":"My Repo","project":{"id":project,"name":"My Project"}});
    let mut item = json!({"id":17,"rev":1,"fields":{"System.TeamProject":"My Project","System.CreatedBy":{"id":actor},"System.Title":"[AI] Fix bug","System.Description":"Body","System.WorkItemType":"Bug","System.State":"CustomReady"}});
    let states = json!({"value":[{"name":"CustomReady","category":"Proposed"},{"name":"Done","category":"Completed"}]});
    let event = candidate(&source, &scope, &repository, &item, &states)
        .unwrap()
        .unwrap();
    assert_eq!(event.event_id, "azure-work-item:contoso#17");
    assert_eq!(
        event.url,
        "https://dev.azure.com/contoso/My%20Project/_workitems/edit/17"
    );
    item["fields"]["System.State"] = json!("Done");
    assert!(candidate(&source, &scope, &repository, &item, &states)
        .unwrap()
        .is_none());
    item["fields"]["System.State"] = json!("CustomReady");
    item["fields"]["System.CreatedBy"]["id"] = json!("44444444-4444-4444-8444-444444444444");
    assert!(candidate(&source, &scope, &repository, &item, &states)
        .unwrap()
        .is_none());
    item["fields"]["System.CreatedBy"]["id"] = json!(actor);
    item["fields"]["System.TeamProject"] = json!("Other");
    assert!(candidate(&source, &scope, &repository, &item, &states).is_err());
    item["fields"]["System.TeamProject"] = json!("My Project");
    item["fields"]["System.Title"] = json!("[ai] Fix bug");
    assert!(candidate(&source, &scope, &repository, &item, &states)
        .unwrap()
        .is_none());
}

mod common;

#[tokio::test]
async fn azure_boards_comment_deferral_after_deletion_does_not_recreate_run_logs() {
    use factory_core::{DeleteRunOutcome, Factory, Settings};
    use std::{
        sync::{Arc, Mutex},
        time::Duration,
    };

    let actor = "33333333-3333-4333-8333-333333333333";
    let scope = AzureRepositoryScope {
        project_id: "11111111-1111-4111-8111-111111111111".into(),
        repository_id: "22222222-2222-4222-8222-222222222222".into(),
    };
    let repository = json!({"id":scope.repository_id,"name":"Repo","project":{"id":scope.project_id,"name":"Project"}});
    let states = json!({"value":[{"name":"Ready","category":"Proposed"}]});
    let deleted = Arc::new(Mutex::new(None::<(Arc<Factory>, String)>));
    let fixture_deleted = deleted.clone();
    let (api, server) = common::azure_http::server(move |method, path, _, _| {
        assert_eq!(method, "GET");
        assert!(path.contains("connectionData"));
        let (factory, run) = fixture_deleted
            .lock()
            .unwrap()
            .take()
            .expect("only one HTTP request before the shared deadline");
        assert!(matches!(
            factory.delete_run(&run).unwrap(),
            DeleteRunOutcome::Deleted { .. }
        ));
        (429, json!({}), Some(60))
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let creds = Arc::new(common::MemoryCredentials::default());
    let mut settings: Settings = serde_json::from_value(json!({"source_connectors":[{"id":"a","label":"A","type":"azure_devops","account":actor,"token":"fixture","azure_devops":{"organization":"contoso","repositories":[scope],"boards":[scope]}}]})).unwrap();
    settings.issue_node_comments_enabled = true;
    settings
        .flows
        .iter_mut()
        .find(|f| f.id == "new_issue")
        .unwrap()
        .nodes
        .truncate(1);
    let factory = Factory::open_with_provider_apis(dir.path().into(), &api, &api, creds).unwrap();
    factory.save_settings(settings.clone()).unwrap();
    let capture = |id| {
        let item = json!({"id":id,"rev":1,"fields":{"System.TeamProject":"Project","System.CreatedBy":{"id":actor},"System.Title":"[AI] Fix bug","System.Description":"Body","System.WorkItemType":"Bug","System.State":"Ready"}});
        let event = candidate(
            &settings.source_connectors[0],
            &scope,
            &repository,
            &item,
            &states,
        )
        .unwrap()
        .unwrap();
        let run = factory.enqueue(event).unwrap().unwrap();
        factory.set_run_status(&run, "failed", None).unwrap();
        run
    };
    let first = capture(17);
    let second = capture(18);
    let db = rusqlite::Connection::open(dir.path().join("factory.sqlite3")).unwrap();
    // Force selection order without relying on timestamp resolution.
    db.execute(
        "UPDATE issue_node_comments SET next_at='2000-01-01T00:00:00Z' WHERE run_id=?1",
        [&first],
    )
    .unwrap();
    let log_dir = dir.path().join("sessions").join(&first);
    std::fs::create_dir_all(&log_dir).unwrap();
    std::fs::write(log_dir.join("original.log"), "before deletion").unwrap();
    *deleted.lock().unwrap() = Some((factory.clone(), first.clone()));
    factory.start_notification_delivery();
    let wait = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let (state, failures, next_at): (String, u32, String) = db
                .query_row(
                    "SELECT state,failures,next_at FROM issue_node_comments WHERE run_id=?1",
                    [&second],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap();
            if chrono::DateTime::parse_from_rfc3339(&next_at).unwrap()
                > chrono::Utc::now() + chrono::Duration::seconds(30)
            {
                assert_eq!(state, "pending");
                assert_eq!(failures, 0);
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    factory.shutdown().await;
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
    wait.unwrap();
    assert!(deleted.lock().unwrap().is_none());
    assert!(!log_dir.exists());
    assert!(factory.run_detail(&first).is_err());
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM issue_node_comments WHERE run_id=?1",
            [&first],
            |r| r.get::<_, u32>(0)
        )
        .unwrap(),
        0
    );
}

#[tokio::test]
async fn azure_boards_comment_success_shared_deadline_blocks_new_job_after_restart() {
    shared_deadline_after_restart(false, false, false, false, false, None).await;
}

#[tokio::test]
async fn azure_boards_comment_shared_deadline_blocks_undeferred_and_new_jobs_after_restart() {
    shared_deadline_after_restart(true, false, false, false, false, None).await;
}

#[tokio::test]
async fn azure_boards_incomplete_success_receipt_defers_at_final_attempt_and_reconciles_after_restart(
) {
    shared_deadline_after_restart(false, true, false, false, false, None).await;
}

#[tokio::test]
async fn azure_boards_invalid_alias_success_defers_at_final_attempt_and_reconciles_after_restart() {
    shared_deadline_after_restart(false, true, false, false, true, None).await;
}

#[tokio::test]
async fn azure_boards_missing_author_receipt_reconciles_paginated_after_restart() {
    shared_deadline_after_restart(false, true, true, false, false, None).await;
}

#[tokio::test]
async fn azure_boards_partial_id_conflict_after_restart_cannot_confirm_or_resend() {
    shared_deadline_after_restart(false, true, true, true, false, None).await;
}

#[derive(Clone, Copy)]
enum InvalidPostReceipt {
    MalformedAuthor,
    ContradictoryAuthor,
    WrongWorkItem,
    WrongDigest,
}

#[tokio::test]
async fn azure_boards_invalid_post_receipt_malformed_author_defers_at_final_attempt() {
    shared_deadline_after_restart(
        false,
        true,
        false,
        false,
        false,
        Some(InvalidPostReceipt::MalformedAuthor),
    )
    .await;
}

#[tokio::test]
async fn azure_boards_invalid_post_receipt_contradictory_author_defers_at_final_attempt() {
    shared_deadline_after_restart(
        false,
        true,
        false,
        false,
        false,
        Some(InvalidPostReceipt::ContradictoryAuthor),
    )
    .await;
}

#[tokio::test]
async fn azure_boards_invalid_post_receipt_wrong_work_item_defers_at_final_attempt() {
    shared_deadline_after_restart(
        false,
        true,
        false,
        false,
        false,
        Some(InvalidPostReceipt::WrongWorkItem),
    )
    .await;
}

#[tokio::test]
async fn azure_boards_invalid_post_receipt_wrong_digest_defers_at_final_attempt() {
    shared_deadline_after_restart(
        false,
        true,
        false,
        false,
        false,
        Some(InvalidPostReceipt::WrongDigest),
    )
    .await;
}

async fn shared_deadline_after_restart(
    reject_first: bool,
    incomplete_receipt: bool,
    missing_author: bool,
    conflicting_id: bool,
    invalid_alias: bool,
    invalid_post: Option<InvalidPostReceipt>,
) {
    use factory_core::{
        context::factory::infrastructure::repositories::store::Store, Factory, Settings,
    };
    use std::{
        sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        },
        time::Duration,
    };
    let actor = "33333333-3333-4333-8333-333333333333";
    let other_actor = "44444444-4444-4444-8444-444444444444";
    let project = "11111111-1111-4111-8111-111111111111";
    let repo = "22222222-2222-4222-8222-222222222222";
    let scope = AzureRepositoryScope {
        project_id: project.into(),
        repository_id: repo.into(),
    };
    let repository = json!({"id":repo,"name":"Repo","project":{"id":project,"name":"Project"}});
    let item = move |id: u64| json!({"id":id,"rev":1,"fields":{"System.TeamProject":"Project","System.CreatedBy":{"id":if id == 21 {other_actor} else {actor}},"System.Title":"[AI] Fix bug","System.Description":"Body","System.WorkItemType":"Bug","System.State":"Ready"}});
    let states = json!({"value":[{"name":"Ready","category":"Proposed"}]});
    let requests = Arc::new(AtomicUsize::new(0));
    let count = requests.clone();
    let first_post = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let post_count = Arc::new(AtomicUsize::new(0));
    let fixture_posts = post_count.clone();
    let captured_repo = repository.clone();
    let comments = Arc::new(std::sync::Mutex::new(std::collections::HashMap::<
        String,
        serde_json::Value,
    >::new()));
    let recorded_comments = comments.clone();
    let mutating_time = Arc::new(std::sync::Mutex::new(None));
    let recorded_time = mutating_time.clone();
    let lost = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let lost_fixture = lost.clone();
    let reconciliation_rate = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let reconcile_fixture = reconciliation_rate.clone();
    let second_page = Arc::new(AtomicUsize::new(0));
    let fixture_second_page = second_page.clone();
    let track_resumed_reads = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let fixture_track_reads = track_resumed_reads.clone();
    let resumed_reads = Arc::new(std::sync::Mutex::new(Vec::new()));
    let fixture_resumed_reads = resumed_reads.clone();
    let (api, server) = common::azure_http::server(move |method, path, headers, body| {
        if path == "/user" {
            return (200,json!({"login":"alice"}),None);
        }
        if path.starts_with("/repos/acme/repo/issues/41/comments") {
            assert!(headers.lines().any(|line| line == "authorization: Bearer github-fixture"));
            return if method == "POST" { (201,json!({"id":9041,"body":body["body"],"user":{"login":"alice"}}),None) } else {(200,json!([]),None)};
        }
        let independent_actor = headers.lines().any(|line| line == "authorization: Basic Om90aGVyLWFjdG9y");
        let authenticated_actor = if independent_actor {other_actor} else {actor};
        let limited_org = path.starts_with("/contoso/") && !independent_actor;
        let target = path.split('?').next().unwrap();
        let id = target.split('/').nth_back(1).and_then(|id| id.parse::<u64>().ok()).unwrap_or_default();
        if limited_org {
            count.fetch_add(1, Ordering::SeqCst);
        }
        let tracked_read = fixture_track_reads.load(Ordering::SeqCst) && limited_org
            && method == "GET" && headers.lines().any(|line| line == "authorization: Basic OmZpeHR1cmU=");
        if tracked_read {
            fixture_resumed_reads.lock().unwrap().push((path.to_owned(), std::time::Instant::now()));
        }
        if path.contains("connectionData") {
            (
                200,
                json!({"authenticatedUser":{"id":authenticated_actor},"authorizedUser":{"id":authenticated_actor}}),
                tracked_read.then_some(3),
            )
        } else if path.contains("/comments") {
            if method == "POST" {
                if limited_org {
                    fixture_posts.fetch_add(1, Ordering::SeqCst);
                    let first = first_post.swap(false, Ordering::SeqCst);
                    if first { *recorded_time.lock().unwrap() = Some(chrono::Utc::now()); }
                    if first && reject_first {
                        return (429, json!({"message":"rate limited"}), Some(60));
                    }
                    let record = if incomplete_receipt {
                        json!({"commentId":if conflicting_id && id == 17 {9999} else {9000+id},"createdBy":{"id":actor},"text":body["text"]})
                    } else {
                        json!({"id":9000+id,"createdBy":{"id":actor},"text":body["text"]})
                    };
                    assert!(recorded_comments.lock().unwrap().insert(target.to_owned(),record.clone()).is_none());
                    if reject_first && id == 17 {
                        lost_fixture.store(true, Ordering::SeqCst);
                        return (0, serde_json::Value::Null, None);
                    }
                    if first && incomplete_receipt {
                        if let Some(invalid) = invalid_post {
                            let mut receipt = record.clone();
                            match invalid {
                                InvalidPostReceipt::MalformedAuthor => receipt["createdBy"] = json!(42),
                                InvalidPostReceipt::ContradictoryAuthor => receipt["createdBy"]["id"] = json!(other_actor),
                                InvalidPostReceipt::WrongWorkItem => receipt["workItemId"] = json!(id + 1),
                                InvalidPostReceipt::WrongDigest => receipt["text"] = json!(format!("{}\nWrong content", body["text"].as_str().unwrap())),
                            }
                            return (200, receipt, Some(60));
                        }
                        if invalid_alias {
                            return (200, json!({"id":"invalid","commentId":9000+id,"createdBy":{"id":actor},"text":body["text"]}), Some(60));
                        }
                        return (200, if missing_author {json!({"commentId":9000+id,"text":body["text"]})} else {json!({"createdBy":{"id":actor},"text":body["text"]})}, Some(60));
                    }
                    return (200, record, first.then_some(60));
                }
                (
                    200,
                    json!({"id":9000+id,"createdBy":{"id":authenticated_actor},"text":body["text"]}),
                    None,
                )
            } else {
                if reject_first && id == 17 && lost_fixture.load(Ordering::SeqCst)
                    && !reconcile_fixture.swap(true, Ordering::SeqCst) {
                    return (429, json!({}), Some(60));
                }
                let records = recorded_comments.lock().unwrap();
                if missing_author && id == 17 && records.contains_key(target) {
                    assert!(target.starts_with(&format!("/contoso/{project}/_apis/wit/workItems/17/comments")));
                    if path.contains("continuationToken=second%2Fpage") {
                        fixture_second_page.fetch_add(1, Ordering::SeqCst);
                        return (200,json!({"count":1,"totalCount":2,"comments":[records[target]]}),tracked_read.then_some(3));
                    }
                    assert!(!path.contains("continuationToken="));
                    return (200,json!({"count":1,"totalCount":2,"comments":[{"id":99,"text":"Unrelated"}],"continuationToken":"second/page","nextPage":"https://untrusted.invalid/ignored"}),tracked_read.then_some(3));
                }
                (200, json!({"comments":records.get(target).into_iter().collect::<Vec<_>>()}), None)
            }
        } else if path.contains("/workitems/") {
            let id = path
                .split('?')
                .next()
                .unwrap()
                .rsplit('/')
                .next()
                .unwrap()
                .parse()
                .unwrap();
            (200, item(id), None)
        } else {
            (200, captured_repo.clone(), None)
        }
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let creds = Arc::new(common::MemoryCredentials::default());
    let mut settings:Settings=serde_json::from_value(json!({"source_connectors":[{"id":"a","label":"A","type":"azure_devops","account":actor,"token":"fixture","azure_devops":{"organization":"contoso","repositories":[scope],"boards":[scope]}}]})).unwrap();
    let mut independent = settings.source_connectors[0].clone();
    independent.id = "b".into();
    independent.label = "B".into();
    independent.azure_devops.as_mut().unwrap().organization = "other".into();
    settings.source_connectors.push(independent);
    let mut second = settings.source_connectors[0].clone();
    second.id = "same-key".into();
    second.label = "Same key".into();
    second.token = Some("different-fixture-pat".into());
    settings.source_connectors.push(second);
    let mut different_actor = settings.source_connectors[0].clone();
    different_actor.account = other_actor.into();
    different_actor.id = "different-actor".into();
    different_actor.label = "Different actor".into();
    different_actor.token = Some("other-actor".into());
    settings.source_connectors.push(different_actor);
    settings.source_connectors.push(SourceConnector {
        id: "github".into(),
        label: "GitHub".into(),
        account: "alice".into(),
        token: Some("github-fixture".into()),
        owners: vec!["acme".into()],
        authors: vec!["alice".into()],
        ..Default::default()
    });
    settings.issue_node_comments_enabled = true;
    let flow = settings
        .flows
        .iter_mut()
        .find(|f| f.id == "new_issue")
        .unwrap();
    flow.nodes.truncate(1);
    flow.nodes[0].depends_on.clear();
    let event_for = |id| {
        if id == 41 {
            return common::from_source(
                factory_core::TriggerEvent::issue("acme/repo", 41, "[AI] GitHub", "alice", ""),
                "github",
            );
        }
        candidate(
            &settings.source_connectors[match id {
                20 | 22 | 23 => 1,
                18 | 19 => 2,
                21 => 3,
                _ => 0,
            }],
            &scope,
            &repository,
            &item(id),
            &states,
        )
        .unwrap()
        .unwrap()
    };
    let capture = |factory: &Factory, id, creds: Arc<common::MemoryCredentials>| {
        let run = factory.enqueue(event_for(id)).unwrap().unwrap();
        let store = Store::open_with_credentials(dir.path(), creds).unwrap();
        let mut node = store.nodes(&run).unwrap().remove(0);
        node.status = "succeeded".into();
        node.result = Some(json!({"status":"succeeded","summary":"Done","artifacts":[],"data":{}}));
        store.save_node(&run, &node).unwrap();
        run
    };
    let factory =
        Factory::open_with_provider_apis(dir.path().into(), &api, &api, creds.clone()).unwrap();
    factory.save_settings(settings.clone()).unwrap();
    let run = capture(&factory, 17, creds.clone());
    let db = rusqlite::Connection::open(dir.path().join("factory.sqlite3")).unwrap();
    if incomplete_receipt {
        db.execute(
            "UPDATE issue_node_comments SET failures=4 WHERE run_id=?1",
            [&run],
        )
        .unwrap();
    }
    let prior_failures = if incomplete_receipt { 4 } else { 0 };
    let mut existing_next_at = None;
    let existing = if reject_first {
        let run = capture(&factory, 19, creds.clone());
        let next_at = (chrono::Utc::now() + chrono::Duration::seconds(30)).to_rfc3339();
        existing_next_at = Some(next_at.clone());
        db.execute(
            "UPDATE issue_node_comments SET next_at=?2,failures=1,last_error='fixture_prior_failure' WHERE run_id=?1",
            rusqlite::params![run, next_at],
        )
        .unwrap();
        Some(run)
    } else {
        None
    };
    let mut disabled = factory.settings().unwrap();
    disabled
        .flows
        .iter_mut()
        .find(|f| f.id == "new_issue")
        .unwrap()
        .enabled = false;
    factory.save_settings(disabled).unwrap();
    factory.start_notification_delivery();
    let wait = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let (state, failures, next_at): (String, u32, String) = db
                .query_row(
                    "SELECT state,failures,next_at FROM issue_node_comments WHERE run_id=?1",
                    [&run],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap();
            let deferred = chrono::DateTime::parse_from_rfc3339(&next_at).unwrap()
                > chrono::Utc::now() + chrono::Duration::seconds(30);
            if state == "exhausted" {
                panic!("receipt exhausted delivery with {failures} failures");
            }
            if (!reject_first && !incomplete_receipt && state == "delivered")
                || ((reject_first || incomplete_receipt) && state == "pending" && deferred)
            {
                assert_eq!(failures, prior_failures);
                break;
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    })
    .await;
    factory.shutdown().await;
    drop(factory);
    wait.unwrap();
    let before = requests.load(Ordering::SeqCst);
    let rate_key = format!("azure-rate-limit:contoso:{actor}");
    let deadline: String = db
        .query_row(
            "SELECT json_extract(json,'$.resume_at') FROM observations WHERE key=?1",
            [&rate_key],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        chrono::DateTime::parse_from_rfc3339(&deadline).unwrap()
            >= mutating_time.lock().unwrap().unwrap() + chrono::Duration::seconds(60)
    );
    if reject_first || incomplete_receipt {
        let (node, revision, next_at): (String, u32, String) = db
            .query_row(
                "SELECT node_id,revision,next_at FROM issue_node_comments WHERE run_id=?1",
                [&run],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        let log = std::fs::read_to_string(
            dir.path()
                .join("sessions")
                .join(&run)
                .join(format!("{node}.log")),
        )
        .unwrap_or_default();
        assert!(log.contains(&format!(
            "issue_node_comment_delivery_deferred revision={revision} reason=rate_limited resume_at={next_at}"
        )), "missing deferral diagnostic: {log}");
        assert!(!log.contains("different-fixture-pat"));
    }
    if incomplete_receipt {
        let (state, receipt): (String, Option<String>) = db
            .query_row(
                "SELECT state,receipt FROM issue_node_comments WHERE run_id=?1",
                [&run],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(state, "pending");
        assert!(receipt.is_none());
        let sending:u32=db.query_row("SELECT count(*) FROM observations WHERE key LIKE 'azure-wit-comment:%' AND json_extract(json,'$.state')='sending'",[],|r|r.get(0)).unwrap();
        assert_eq!(sending, 1);
        assert_eq!(post_count.load(Ordering::SeqCst), 1);
    }
    if !reject_first && !incomplete_receipt {
        let receipt: String = db
            .query_row(
                "SELECT receipt FROM issue_node_comments WHERE run_id=?1",
                [&run],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&receipt).unwrap()["comment_id"],
            9017
        );
    }
    if let Some(run) = &existing {
        let unchanged:(String,u32,Option<String>,Option<String>)=db.query_row("SELECT next_at,failures,receipt,last_error FROM issue_node_comments WHERE run_id=?1",[run],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).unwrap();
        assert_eq!(
            unchanged,
            (
                existing_next_at.take().unwrap(),
                1,
                None,
                Some("fixture_prior_failure".into())
            )
        );
        db.execute(
            "UPDATE issue_node_comments SET next_at=?2 WHERE run_id=?1",
            rusqlite::params![run, chrono::Utc::now().to_rfc3339()],
        )
        .unwrap();
    }
    let factory =
        Factory::open_with_provider_apis(dir.path().into(), &api, &api, creds.clone()).unwrap();
    factory.save_settings(settings.clone()).unwrap();
    let run2 = capture(&factory, 18, creds.clone());
    let independent = capture(&factory, 20, creds.clone());
    let different_actor_run = capture(&factory, 21, creds.clone());
    let github_run = capture(&factory, 41, creds.clone());
    factory.start_notification_delivery();
    let wait = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            assert_eq!(before, requests.load(Ordering::SeqCst), "premature Azure HTTP after restart");
            let row: (String, u32, String) = db
                .query_row(
                    "SELECT state,failures,next_at FROM issue_node_comments WHERE run_id=?1",
                    [&run2],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap();
            if chrono::DateTime::parse_from_rfc3339(&row.2).unwrap()
                >= chrono::DateTime::parse_from_rfc3339(&deadline).unwrap()
            {
                assert_eq!(row.0, "pending");
                assert_eq!(row.1, 0);
                if let Some(run)=&existing {
                    let old:(String,u32,String)=db.query_row("SELECT state,failures,next_at FROM issue_node_comments WHERE run_id=?1",[run],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
                    if chrono::DateTime::parse_from_rfc3339(&old.2).unwrap()<chrono::DateTime::parse_from_rfc3339(&deadline).unwrap() {
                        tokio::time::sleep(Duration::from_millis(30)).await;
                        continue;
                    }
                    assert_eq!(old.0,"pending");assert_eq!(old.1,1);
                }
                let delivered = [&independent,&different_actor_run,&github_run].into_iter().all(|id| {
                    let state:String=db.query_row("SELECT state FROM issue_node_comments WHERE run_id=?1",[id],|r|r.get(0)).unwrap();
                    state == "delivered"
                });
                if delivered {break;}
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    })
    .await;
    factory.shutdown().await;
    drop(factory);
    wait.unwrap();
    assert_eq!(before, requests.load(Ordering::SeqCst));
    let past = (chrono::Utc::now() - chrono::Duration::seconds(1)).to_rfc3339();
    db.execute(
        "UPDATE observations SET json=json_set(json,'$.resume_at',?1) WHERE key=?2",
        rusqlite::params![&past, &rate_key],
    )
    .unwrap();
    db.execute(
        "UPDATE issue_node_comments SET next_at=?1 WHERE state='pending'",
        [&past],
    )
    .unwrap();
    if reject_first {
        let factory =
            Factory::open_with_provider_apis(dir.path().into(), &api, &api, creds.clone()).unwrap();
        factory.start_notification_delivery();
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let (state,failures,next_at,receipt):(String,u32,String,Option<String>)=db.query_row("SELECT state,failures,next_at,receipt FROM issue_node_comments WHERE run_id=?1",[&run],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).unwrap();
                if reconciliation_rate.load(Ordering::SeqCst) && chrono::DateTime::parse_from_rfc3339(&next_at).unwrap() > chrono::Utc::now()+chrono::Duration::seconds(30) {
                    assert_eq!(state,"pending");
                    assert_eq!(failures,0);
                    assert!(receipt.is_none());
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }).await.unwrap();
        factory.shutdown().await;
        drop(factory);
        let sending:u32=db.query_row("SELECT count(*) FROM observations WHERE key LIKE 'azure-wit-comment:%' AND json_extract(json,'$.state')='sending'",[],|r|r.get(0)).unwrap();
        assert_eq!(sending, 1);
        assert!(comments
            .lock()
            .unwrap()
            .values()
            .any(|value| value["id"] == 9017));
        let before_reopen = requests.load(Ordering::SeqCst);
        let factory =
            Factory::open_with_provider_apis(dir.path().into(), &api, &api, creds.clone()).unwrap();
        factory.start_notification_delivery();
        tokio::time::sleep(Duration::from_millis(100)).await;
        factory.shutdown().await;
        drop(factory);
        assert_eq!(requests.load(Ordering::SeqCst), before_reopen);
        db.execute(
            "UPDATE observations SET json=json_set(json,'$.resume_at',?1) WHERE key=?2",
            rusqlite::params![&past, &rate_key],
        )
        .unwrap();
        db.execute(
            "UPDATE issue_node_comments SET next_at=?1 WHERE state='pending'",
            [&past],
        )
        .unwrap();
    }
    let factory =
        Factory::open_with_provider_apis(dir.path().into(), &api, &api, creds.clone()).unwrap();
    track_resumed_reads.store(missing_author, Ordering::SeqCst);
    factory.start_notification_delivery();
    if missing_author {
        // Each successful limited read advances the cursor and lets an
        // independent organization deliver while the next read is deferred.
        for (expected_reads, other_item) in [(1, 22), (4, 23)] {
            let deadline = tokio::time::timeout(Duration::from_secs(8), async {
                loop {
                    let (state, failures, next_at): (String, u32, String) = db
                    .query_row(
                        "SELECT state,failures,next_at FROM issue_node_comments WHERE run_id=?1",
                        [&run],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .unwrap();
                    let deadline = chrono::DateTime::parse_from_rfc3339(&next_at).unwrap();
                    assert_eq!(state, "pending");
                    assert_eq!(failures, prior_failures);
                    if deadline > chrono::Utc::now()
                        && resumed_reads.lock().unwrap().len() == expected_reads
                    {
                        let shared: String = db.query_row(
                            "SELECT json_extract(json,'$.resume_at') FROM observations WHERE key=?1",
                            [&rate_key], |r|r.get(0)).unwrap();
                        assert!(deadline >= chrono::DateTime::parse_from_rfc3339(&shared).unwrap());
                        let receipt: Option<String> = db.query_row(
                            "SELECT receipt FROM issue_node_comments WHERE run_id=?1", [&run], |r|r.get(0)).unwrap();
                        assert!(receipt.is_none());
                        break deadline;
                    }
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await
            .unwrap();
            let other_run = capture(&factory, other_item, creds.clone());
            tokio::time::timeout(Duration::from_secs(3), async {
                loop {
                    assert!(
                        chrono::Utc::now() < deadline,
                        "other origin did not advance inside the rate window"
                    );
                    assert_eq!(resumed_reads.lock().unwrap().len(), expected_reads);
                    let state: String = db
                        .query_row(
                            "SELECT state FROM issue_node_comments WHERE run_id=?1",
                            [&other_run],
                            |r| r.get(0),
                        )
                        .unwrap();
                    if state == "delivered" {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await
            .unwrap();
        }
    }
    let resumed = tokio::time::timeout(
        Duration::from_secs(if missing_author { 20 } else { 5 }),
        async {
            loop {
                let pending: u32 = db
                    .query_row(
                        "SELECT count(*) FROM issue_node_comments WHERE state!='delivered'",
                        [],
                        |r| r.get(0),
                    )
                    .unwrap();
                if conflicting_id {
                    let (state, receipt): (String, Option<String>) = db
                        .query_row(
                            "SELECT state,receipt FROM issue_node_comments WHERE run_id=?1",
                            [&run],
                            |r| Ok((r.get(0)?, r.get(1)?)),
                        )
                        .unwrap();
                    assert_ne!(state, "delivered", "{receipt:?}");
                    if state == "exhausted" && pending == 1 {
                        assert!(receipt.is_none());
                        break;
                    }
                } else if pending == 0 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
        },
    )
    .await;
    factory.shutdown().await;
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
    resumed.unwrap();
    if conflicting_id {
        let sending: u32 = db.query_row("SELECT count(*) FROM observations WHERE key LIKE 'azure-wit-comment:%' AND json_extract(json,'$.state')='sending'", [], |r|r.get(0)).unwrap();
        assert_eq!(sending, 1);
        assert_eq!(post_count.load(Ordering::SeqCst), 2);
        return;
    }
    for (run_id, item_id) in [(&run, 17), (&run2, 18)] {
        let (receipt, failures): (String, u32) = db
            .query_row(
                "SELECT receipt,failures FROM issue_node_comments WHERE run_id=?1",
                [run_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&receipt).unwrap()["comment_id"],
            9000 + item_id
        );
        assert_eq!(failures, if item_id == 17 { prior_failures } else { 0 });
    }
    if missing_author {
        assert_eq!(second_page.load(Ordering::SeqCst), 1);
        let reads = resumed_reads.lock().unwrap();
        assert_eq!(
            reads.len(),
            5,
            "successful limited reads repeated: {reads:?}"
        );
        assert!(reads[0].0.contains("connectionData"));
        assert!(reads[1].0.contains("/git/repositories/"));
        assert!(reads[2].0.contains("/wit/workitems/17?"));
        assert!(
            reads[3].0.contains("/workItems/17/comments")
                && !reads[3].0.contains("continuationToken")
        );
        assert!(reads[4].0.contains("continuationToken=second%2Fpage"));
        assert!(reads[1].1.duration_since(reads[0].1) >= Duration::from_secs(3));
        assert!(reads[4].1.duration_since(reads[3].1) >= Duration::from_secs(3));
        let confirmed: u32 = db.query_row("SELECT count(*) FROM observations WHERE key LIKE 'azure-wit-comment:%' AND json_extract(json,'$.state')='confirmed' AND json_extract(json,'$.id')=9017", [], |r|r.get(0)).unwrap();
        assert_eq!(confirmed, 1);
    }
    assert_eq!(
        comments.lock().unwrap().len(),
        if reject_first { 3 } else { 2 }
    );
    assert_eq!(
        post_count.load(Ordering::SeqCst),
        if reject_first { 4 } else { 2 }
    );
}

#[tokio::test]
async fn azure_comment_partial_get_identity_survives_restart() {
    comment_delivery_regression(false, false, None, false, true).await;
}

#[tokio::test]
async fn azure_comment_verified_page_identity_survives_restart() {
    comment_delivery_regression_inner(false, false, None, false, true, true, None).await;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PreexistingComment {
    NoIds,
    NullAliases,
    ZeroAliases,
    KnownIdThenMissing,
    KnownIdThenConflicting,
    InvalidHeader,
    CountMismatch,
    ConflictingAliases,
    InvalidAlias,
    InvalidBeforeValid,
    InvalidAliasBeforeValid,
}

#[tokio::test]
async fn azure_comment_preexisting_marker_without_id_blocks_resend() {
    comment_delivery_regression_inner(
        false,
        false,
        None,
        false,
        true,
        false,
        Some(PreexistingComment::NoIds),
    )
    .await;
}

#[tokio::test]
async fn azure_comment_preexisting_null_aliases() {
    comment_delivery_regression_inner(
        false,
        false,
        None,
        false,
        true,
        false,
        Some(PreexistingComment::NullAliases),
    )
    .await;
}

#[tokio::test]
async fn azure_comment_preexisting_zero_aliases() {
    comment_delivery_regression_inner(
        false,
        false,
        None,
        false,
        true,
        false,
        Some(PreexistingComment::ZeroAliases),
    )
    .await;
}

#[tokio::test]
async fn azure_comment_preexisting_known_id_survives_missing_aliases() {
    comment_delivery_regression_inner(
        false,
        false,
        None,
        false,
        true,
        false,
        Some(PreexistingComment::KnownIdThenMissing),
    )
    .await;
}

#[tokio::test]
async fn azure_comment_preexisting_invalid_header_preserves_receipt() {
    comment_delivery_regression_inner(
        false,
        false,
        None,
        false,
        true,
        false,
        Some(PreexistingComment::InvalidHeader),
    )
    .await;
}

#[tokio::test]
async fn azure_comment_preexisting_count_mismatch_preserves_receipt() {
    comment_delivery_regression_inner(
        false,
        false,
        None,
        false,
        true,
        false,
        Some(PreexistingComment::CountMismatch),
    )
    .await;
}

#[tokio::test]
async fn azure_comment_preexisting_conflicting_aliases_preserves_receipt() {
    comment_delivery_regression_inner(
        false,
        false,
        None,
        false,
        true,
        false,
        Some(PreexistingComment::ConflictingAliases),
    )
    .await;
}

#[tokio::test]
async fn azure_comment_preexisting_invalid_alias_preserves_receipt() {
    comment_delivery_regression_inner(
        false,
        false,
        None,
        false,
        true,
        false,
        Some(PreexistingComment::InvalidAlias),
    )
    .await;
}

#[tokio::test]
async fn azure_comment_preexisting_invalid_before_valid_preserves_receipt() {
    comment_delivery_regression_inner(
        false,
        false,
        None,
        false,
        true,
        false,
        Some(PreexistingComment::InvalidBeforeValid),
    )
    .await;
}

#[tokio::test]
async fn azure_comment_preexisting_known_id_survives_conflicting_aliases() {
    comment_delivery_regression_inner(
        false,
        false,
        None,
        false,
        true,
        false,
        Some(PreexistingComment::KnownIdThenConflicting),
    )
    .await;
}

#[tokio::test]
async fn azure_comment_preexisting_invalid_alias_before_valid_preserves_receipt() {
    comment_delivery_regression_inner(
        false,
        false,
        None,
        false,
        true,
        false,
        Some(PreexistingComment::InvalidAliasBeforeValid),
    )
    .await;
}

#[tokio::test]
async fn azure_comment_claim_revalidates_prefix_before_send() {
    comment_delivery_regression(false, false, None, true, false).await;
}

#[tokio::test]
async fn azure_comment_claim_recovers_when_pat_rotates_before_send() {
    comment_delivery_regression(true, false, None, false, false).await;
}

#[tokio::test]
async fn azure_comment_rate_limited_reads_defer_without_consuming_attempts() {
    comment_delivery_regression(false, false, None, false, false).await;
}

#[tokio::test]
async fn azure_comment_wrong_work_item_cannot_confirm_or_resend() {
    comment_delivery_regression(false, true, None, false, false).await;
}

#[tokio::test]
async fn azure_comment_incomplete_pagination_cannot_send() {
    comment_delivery_regression(
        false,
        false,
        Some(json!({"comments":[],"continuationToken":123})),
        false,
        false,
    )
    .await;
}

#[tokio::test]
async fn azure_comment_next_page_without_token_cannot_send() {
    comment_delivery_regression(
        false,
        false,
        Some(json!({"comments":[],"count":0,"nextPage":"https://example.invalid/next"})),
        false,
        false,
    )
    .await;
}

#[tokio::test]
async fn azure_comment_next_page_with_null_token_cannot_send() {
    comment_delivery_regression(false, false, Some(json!({"comments":[],"count":0,"nextPage":"https://example.invalid/next","continuationToken":null})), false, false).await;
}

#[tokio::test]
async fn azure_comment_total_count_without_continuation_cannot_send() {
    comment_delivery_regression(
        false,
        false,
        Some(json!({"comments":[],"count":0,"totalCount":1})),
        false,
        false,
    )
    .await;
}

#[tokio::test]
async fn azure_comment_total_count_from_prior_page_cannot_be_ignored() {
    comment_delivery_regression(false, false, Some(json!([
        {"comments":[{"id":99,"text":"Unrelated"}],"count":1,"totalCount":2,"continuationToken":"next"},
        {"comments":[],"count":0}
    ])), false, false).await;
}

#[tokio::test]
async fn azure_comment_count_mismatch_cannot_send() {
    comment_delivery_regression(
        false,
        false,
        Some(json!({"comments":[],"count":1})),
        false,
        false,
    )
    .await;
}

async fn comment_delivery_regression(
    rotate: bool,
    wrong_item: bool,
    incomplete_page: Option<serde_json::Value>,
    prefix: bool,
    partial_get: bool,
) {
    comment_delivery_regression_inner(
        rotate,
        wrong_item,
        incomplete_page,
        prefix,
        partial_get,
        false,
        None,
    )
    .await;
}

async fn comment_delivery_regression_inner(
    rotate: bool,
    wrong_item: bool,
    incomplete_page: Option<serde_json::Value>,
    prefix: bool,
    partial_get: bool,
    verified_page: bool,
    preexisting: Option<PreexistingComment>,
) {
    let incomplete = incomplete_page.is_some();
    use factory_core::{
        context::factory::infrastructure::repositories::store::Store, Credentials, Factory,
        Settings,
    };
    use std::{
        sync::{Arc, Mutex},
        time::Duration,
    };
    let actor = "33333333-3333-4333-8333-333333333333";
    let project = "11111111-1111-4111-8111-111111111111";
    let repo = "22222222-2222-4222-8222-222222222222";
    let scope = AzureRepositoryScope {
        project_id: project.into(),
        repository_id: repo.into(),
    };
    let repository = json!({"id":repo,"name":"Repo","project":{"id":project,"name":"Project"}});
    let item = json!({"id":17,"rev":1,"fields":{"System.TeamProject":"Project","System.CreatedBy":{"id":actor},"System.Title":"[AI] Fix bug","System.Description":"Body","System.WorkItemType":"Bug","System.State":"Ready"}});
    let states = json!({"value":[{"name":"Ready","category":"Proposed"}]});
    let comments = Arc::new(Mutex::new(Vec::new()));
    let recorded = comments.clone();
    let phase = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let fixture_phase = phase.clone();
    let fixture_repo = repository.clone();
    let fixture_item = item.clone();
    let reads = Arc::new(Mutex::new(std::collections::HashMap::<String, usize>::new()));
    let recorded_reads = reads.clone();
    let (api, server) = common::azure_http::server_with_continuation(move |method, path, headers, body| {
        if !rotate && !prefix && !partial_get && !wrong_item && !incomplete && method == "GET" {
            let mut rows = recorded_reads.lock().unwrap();
            let count = rows.entry(path.into()).or_default();
            *count += 1;
            if *count == 1 {
                return (429, json!({}), Some(0), None);
            }
        }
        let response = if path.contains("connectionData") {
            json!({"authenticatedUser":{"id":actor},"authorizedUser":{"id":actor}})
        } else if path.contains("/comments") {
            if method == "POST" {
                assert!(headers.lines().any(|line| line
                    == if rotate {
                        "authorization: Basic OnJvdGF0ZWQ="
                    } else {
                        "authorization: Basic OmZpeHR1cmU="
                    }));
                let row = json!({"id":17,"workItemId":if wrong_item {18} else {17},"createdBy":{"id":actor},"text":body["text"]});
                recorded.lock().unwrap().push(row.clone());
                if partial_get { return (0, serde_json::Value::Null, None, None); }
                row
            } else {
                if let Some(page) = &incomplete_page {
                    if page.is_array() {
                        page[usize::from(path.contains("continuationToken=next"))].clone()
                    } else {
                        page.clone()
                    }
                } else {
                    let mut rows = recorded.lock().unwrap().clone();
                    if let Some(mode) = preexisting.filter(|_| !rows.is_empty()) {
                        match fixture_phase.load(std::sync::atomic::Ordering::SeqCst) {
                            0 => return (500, json!({}), None, None),
                            1 => {
                                match mode {
                                    PreexistingComment::NoIds => { rows[0].as_object_mut().unwrap().remove("id"); }
                                    PreexistingComment::NullAliases => { rows[0]["id"] = json!(null); rows[0]["commentId"] = json!(null); }
                                    PreexistingComment::ZeroAliases => { rows[0]["id"] = json!(0); rows[0]["commentId"] = json!(0); }
                                    PreexistingComment::KnownIdThenMissing | PreexistingComment::KnownIdThenConflicting | PreexistingComment::CountMismatch => return (200, json!({"comments":rows,"count":2}), None, None),
                                    PreexistingComment::ConflictingAliases => { rows[0]["commentId"] = json!(99); }
                                    PreexistingComment::InvalidAlias => { rows[0]["id"] = json!("invalid"); }
                                    PreexistingComment::InvalidBeforeValid => {
                                        let mut invalid = rows[0].clone();
                                        invalid["createdBy"]["id"] = json!("different");
                                        rows.insert(0, invalid);
                                    }
                                    PreexistingComment::InvalidAliasBeforeValid => {
                                        let mut invalid = rows[0].clone();
                                        invalid["commentId"] = json!(99);
                                        rows.insert(0, invalid);
                                    }
                                    PreexistingComment::InvalidHeader => {}
                                }
                            }
                            2 if mode == PreexistingComment::KnownIdThenMissing => {
                                rows[0].as_object_mut().unwrap().remove("id");
                            }
                            2 if mode == PreexistingComment::KnownIdThenConflicting => {
                                rows[0]["id"] = json!(99);
                                rows[0]["commentId"] = json!(98);
                            }
                            3 if matches!(mode, PreexistingComment::KnownIdThenMissing | PreexistingComment::KnownIdThenConflicting) => {
                                rows[0]["id"] = json!(99);
                            }
                            2 => rows.clear(),
                            _ => {}
                        }
                    } else if partial_get && !rows.is_empty() {
                        match fixture_phase.load(std::sync::atomic::Ordering::SeqCst) {
                            0 => {
                                rows[0]["id"] = json!(99);
                                if verified_page {
                                    if path.contains("continuationToken=next") {
                                        return (500, json!({}), None, None);
                                    }
                                    return (200, json!({"comments": rows, "continuationToken":"next"}), None, None);
                                }
                                rows[0].as_object_mut().unwrap().remove("createdBy");
                            }
                            2 => { rows[0]["id"] = json!(99); }
                            _ => {}
                        }
                    }
                    json!({"comments":rows})
                }
            }
        } else if path.contains("/workitems/") {
            fixture_item.clone()
        } else {
            fixture_repo.clone()
        };
        let invalid_header = preexisting == Some(PreexistingComment::InvalidHeader)
            && method == "GET" && path.contains("/comments")
            && fixture_phase.load(std::sync::atomic::Ordering::SeqCst) == 1;
        (200, response, None, invalid_header.then(|| "é".into()))
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let creds = Arc::new(common::MemoryCredentials::default());
    creds.set("rotated-fixture-key", "rotated").unwrap();
    let mut settings:Settings=serde_json::from_value(json!({"source_connectors":[{"id":"a","label":"A","type":"azure_devops","account":actor,"token":"fixture","azure_devops":{"organization":"contoso","repositories":[scope],"boards":[scope]}}]})).unwrap();
    settings
        .flows
        .iter_mut()
        .find(|f| f.id == "new_issue")
        .unwrap()
        .nodes
        .truncate(1);
    let factory =
        Factory::open_with_provider_apis(dir.path().into(), &api, &api, creds.clone()).unwrap();
    factory.save_settings(settings.clone()).unwrap();
    let event = candidate(
        &settings.source_connectors[0],
        &scope,
        &repository,
        &item,
        &states,
    )
    .unwrap()
    .unwrap();
    let run = factory.enqueue(event).unwrap().unwrap();
    let store = Store::open_with_credentials(dir.path(), creds.clone()).unwrap();
    let mut node = store.nodes(&run).unwrap().remove(0);
    node.status = "succeeded".into();
    node.result = Some(json!({"status":"succeeded","summary":"Done","artifacts":[],"data":{}}));
    store.save_node(&run, &node).unwrap();
    let db = rusqlite::Connection::open(dir.path().join("factory.sqlite3")).unwrap();
    if partial_get {
        use std::sync::atomic::Ordering;
        let mut factory = factory;
        let last_attempt = if matches!(
            preexisting,
            Some(
                PreexistingComment::KnownIdThenMissing | PreexistingComment::KnownIdThenConflicting
            )
        ) {
            4
        } else if preexisting.is_some() {
            3
        } else {
            2
        };
        for attempt in 0..=last_attempt {
            phase.store(attempt, Ordering::SeqCst);
            db.execute(
                "UPDATE issue_node_comments SET next_at='2000-01-01T00:00:00Z' WHERE run_id=?1",
                [&run],
            )
            .unwrap();
            factory.start_notification_delivery();
            tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    let (state, failures, receipt): (String, u32, Option<String>) = db.query_row("SELECT state,failures,receipt FROM issue_node_comments WHERE run_id=?1", [&run], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
                    if attempt < last_attempt {
                        assert_ne!(state, "delivered", "{receipt:?}");
                        if failures as usize > attempt { break; }
                    } else if state == "delivered" {
                        assert_eq!(serde_json::from_str::<serde_json::Value>(&receipt.unwrap()).unwrap()["comment_id"],if preexisting.is_some() {17} else {99});
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            }).await.unwrap();
            factory.shutdown().await;
            drop(factory);
            assert_eq!(comments.lock().unwrap().len(), 1);
            if let Some(mode) = preexisting {
                if attempt == 0 {
                    db.execute(
                        "DELETE FROM observations WHERE key LIKE 'azure-wit-comment:%'",
                        [],
                    )
                    .unwrap();
                } else {
                    let raw: String = db
                        .query_row(
                            "SELECT json FROM observations WHERE key LIKE 'azure-wit-comment:%'",
                            [],
                            |r| r.get(0),
                        )
                        .unwrap();
                    let receipt: serde_json::Value = serde_json::from_str(&raw).unwrap();
                    assert_eq!(
                        receipt["state"],
                        if attempt == last_attempt {
                            "confirmed"
                        } else {
                            "sending"
                        }
                    );
                    assert_eq!(
                        receipt["id"],
                        if matches!(
                            mode,
                            PreexistingComment::NoIds
                                | PreexistingComment::NullAliases
                                | PreexistingComment::ZeroAliases
                                | PreexistingComment::ConflictingAliases
                                | PreexistingComment::InvalidAlias
                        ) && attempt < last_attempt
                        {
                            serde_json::Value::Null
                        } else {
                            json!(17)
                        }
                    );
                }
            }
            factory =
                Factory::open_with_provider_apis(dir.path().into(), &api, &api, creds.clone())
                    .unwrap();
        }
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
        return;
    }
    if wrong_item || incomplete {
        factory.start_notification_delivery();
        tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                let (state, failures, receipt): (String, u32, Option<String>) = db
                    .query_row(
                        "SELECT state,failures,receipt FROM issue_node_comments WHERE run_id=?1",
                        [&run],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .unwrap();
                assert_eq!(state, "pending");
                assert!(receipt.is_none());
                if failures >= 2 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        factory.shutdown().await;
        assert_eq!(comments.lock().unwrap().len(), usize::from(wrong_item));
        let claims: u32 = db.query_row("SELECT count(*) FROM observations WHERE key LIKE 'azure-wit-comment:%' AND json_extract(json,'$.state')='sending'",[],|r|r.get(0)).unwrap();
        assert_eq!(claims, u32::from(wrong_item));
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
        return;
    }
    if !rotate && !prefix {
        factory.start_notification_delivery();
        tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                let (state, failures): (String, u32) = db
                    .query_row(
                        "SELECT state,failures FROM issue_node_comments WHERE run_id=?1",
                        [&run],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .unwrap();
                assert_eq!(failures, 0);
                if state == "delivered" {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        factory.shutdown().await;
        assert_eq!(comments.lock().unwrap().len(), 1);
        {
            let reads = reads.lock().unwrap();
            assert_eq!(reads.len(), 4);
            assert!(reads.values().all(|count| *count == 2));
        }
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
        return;
    }
    db.execute_batch(if prefix {
        "CREATE TRIGGER rotate_comment AFTER INSERT ON observations WHEN NEW.key LIKE 'azure-wit-comment:%' BEGIN UPDATE settings SET json=json_set(json,'$.source_connectors[0].issue_title_prefix','[OTHER]') WHERE id=1; END;"
    } else {
        "CREATE TRIGGER rotate_comment AFTER INSERT ON observations WHEN NEW.key LIKE 'azure-wit-comment:%' BEGIN UPDATE source_credential_refs SET reference='rotated-fixture-key' WHERE connector_id='a'; END;"
    }).unwrap();
    factory.start_notification_delivery();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let failures: u32 = db
                .query_row(
                    "SELECT failures FROM issue_node_comments WHERE run_id=?1",
                    [&run],
                    |r| r.get(0),
                )
                .unwrap();
            assert!(
                comments.lock().unwrap().is_empty(),
                "POST escaped final authorization"
            );
            if failures == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    factory.shutdown().await;
    drop(factory);
    assert!(comments.lock().unwrap().is_empty());
    let state:String=db.query_row("SELECT json_extract(json,'$.state') FROM observations WHERE key LIKE 'azure-wit-comment:%'",[],|r|r.get(0)).unwrap();
    assert_eq!(state, "rejected");
    db.execute_batch("DROP TRIGGER rotate_comment; UPDATE issue_node_comments SET next_at='2000-01-01T00:00:00Z'").unwrap();
    if prefix {
        db.execute_batch("UPDATE settings SET json=json_set(json,'$.source_connectors[0].issue_title_prefix','[AI]') WHERE id=1").unwrap();
    }
    let factory = Factory::open_with_provider_apis(dir.path().into(), &api, &api, creds).unwrap();
    factory.start_notification_delivery();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let state: String = db
                .query_row(
                    "SELECT state FROM issue_node_comments WHERE run_id=?1",
                    [&run],
                    |r| r.get(0),
                )
                .unwrap();
            if state == "delivered" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    factory.shutdown().await;
    assert_eq!(comments.lock().unwrap().len(), 1);
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
}
