mod common;
use chrono::{Duration, TimeZone, Utc};
use factory_core::{context::factory::infrastructure::repositories::store::Store, AzureRateKey};
use std::sync::Arc;

#[test]
fn azure_rate_deadline_survives_reopen_and_never_shortens() {
    let dir = tempfile::tempdir().unwrap();
    let credentials = Arc::new(common::MemoryCredentials::default());
    let key = AzureRateKey::new(" Contoso ", "33333333-3333-4333-8333-333333333333").unwrap();
    let other = AzureRateKey::new("other", &key.actor_id).unwrap();
    let at = Utc.with_ymd_and_hms(2026, 12, 21, 12, 0, 0).unwrap();
    let deadline = at + Duration::seconds(60);
    {
        let store = Store::open_with_credentials(dir.path(), credentials.clone()).unwrap();
        assert_eq!(store.azure_rate_deadline(&key).unwrap(), None);
        assert_eq!(
            store.extend_azure_rate_deadline(&key, deadline).unwrap(),
            deadline
        );
        assert_eq!(
            store
                .extend_azure_rate_deadline(&key, at + Duration::seconds(30))
                .unwrap(),
            deadline
        );
        assert_eq!(store.azure_rate_deadline(&other).unwrap(), None);
    }
    let store = Store::open_with_credentials(dir.path(), credentials).unwrap();
    assert_eq!(store.azure_rate_deadline(&key).unwrap(), Some(deadline));
    assert_eq!(
        store
            .prune_expired_azure_rate_deadlines(deadline - Duration::seconds(1))
            .unwrap(),
        0
    );
    assert_eq!(
        store.prune_expired_azure_rate_deadlines(deadline).unwrap(),
        1
    );
    assert_eq!(store.azure_rate_deadline(&key).unwrap(), None);
}

#[tokio::test]
async fn azure_http_rate_deadline_survives_store_reopen() {
    use factory_core::context::factory::infrastructure::rest_clients::azure_devops::{
        AzureDevOps, AzurePollRead, AzureRateState, AzureReadRequest,
    };
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let actor = "33333333-3333-4333-8333-333333333333";
    let body = serde_json::json!({"authenticatedUser":{"id":actor},"authorizedUser":{"id":actor}})
        .to_string();
    let requests = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = requests.clone();
    let server = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut raw = vec![0; 4096];
            let n = socket.read(&mut raw).await.unwrap();
            let request = String::from_utf8_lossy(&raw[..n]).to_ascii_lowercase();
            assert!(request.contains("/contoso/_apis/connectiondata"));
            assert!(request.contains("authorization: basic "));
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let response = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nRetry-After: 60\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
            socket.write_all(response.as_bytes()).await.unwrap();
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let creds = Arc::new(common::MemoryCredentials::default());
    {
        let store = Arc::new(Store::open_with_credentials(dir.path(), creds.clone()).unwrap());
        let client = AzureDevOps::with_base(
            "fixture",
            "contoso",
            actor,
            &base,
            store.clone(),
            Arc::new(AzureRateState::default()),
        )
        .unwrap();
        assert!(matches!(
            client.poll_read(&AzureReadRequest::Actor).await.unwrap(),
            AzurePollRead::Ready(_)
        ));
        assert!(store
            .azure_rate_deadline(&AzureRateKey::new("contoso", actor).unwrap())
            .unwrap()
            .is_some());
    }
    let store = Arc::new(Store::open_with_credentials(dir.path(), creds).unwrap());
    let client = AzureDevOps::with_base(
        "rotated",
        "CONTOSO",
        actor,
        &base,
        store,
        Arc::new(AzureRateState::default()),
    )
    .unwrap();
    assert!(matches!(
        client.poll_read(&AzureReadRequest::Actor).await.unwrap(),
        AzurePollRead::Deferred { .. }
    ));
    assert_eq!(requests.load(std::sync::atomic::Ordering::SeqCst), 1);
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
}

#[test]
fn azure_candidate_requires_direct_active_reviewer() {
    use factory_core::context::factory::infrastructure::rest_clients::azure_devops::review::candidate;
    use factory_core::{AzureRepositoryScope, SourceConnector};
    let actor = "33333333-3333-4333-8333-333333333333";
    let project = "11111111-1111-4111-8111-111111111111";
    let repo = "22222222-2222-4222-8222-222222222222";
    let source: SourceConnector = serde_json::from_value(serde_json::json!({"id":"azure","label":"Azure","type":"azure_devops","account":actor,"azure_devops":{"organization":"contoso","repositories":[{"project_id":project,"repository_id":repo}]}})).unwrap();
    let scope = AzureRepositoryScope {
        project_id: project.into(),
        repository_id: repo.into(),
    };
    let repository = serde_json::json!({"id":repo,"name":"My Repo","project":{"id":project,"name":"My Project"}});
    let mut pr = serde_json::json!({"pullRequestId":17,"repository":repository,"status":"active","title":"Review","description":"Body","sourceRefName":"refs/heads/feature","targetRefName":"refs/heads/main","reviewers":[{"id":actor,"vote":0}],"createdBy":{"id":actor}});
    let head = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let event = candidate(&source, &scope, &repository, &pr, head)
        .unwrap()
        .unwrap();
    assert_eq!(event.head_sha, head);
    assert_eq!(
        event.url,
        "https://dev.azure.com/contoso/My%20Project/_git/My%20Repo/pullrequest/17"
    );
    pr["reviewers"][0]["vote"] = serde_json::json!(10);
    assert!(candidate(&source, &scope, &repository, &pr, head)
        .unwrap()
        .is_none());
    pr["reviewers"][0]["vote"] = serde_json::json!(0);
    pr["reviewers"][0]["isContainer"] = serde_json::json!(true);
    assert!(candidate(&source, &scope, &repository, &pr, head)
        .unwrap()
        .is_none());
    pr["reviewers"][0]["isContainer"] = serde_json::json!(false);
    pr["reviewers"][0]["hasDeclined"] = serde_json::json!(true);
    assert!(candidate(&source, &scope, &repository, &pr, head)
        .unwrap()
        .is_none());
    pr["reviewers"][0]["hasDeclined"] = serde_json::json!(false);
    pr["status"] = serde_json::json!("completed");
    assert!(candidate(&source, &scope, &repository, &pr, head)
        .unwrap()
        .is_none());
    pr["status"] = serde_json::json!("active");
    pr["forkSource"] = serde_json::json!({"name":"refs/heads/feature","repository":{"id":"44444444-4444-4444-8444-444444444444","project":{"id":project}}});
    assert!(candidate(&source, &scope, &repository, &pr, head).is_err());
}

#[test]
fn azure_original_resource_url_uses_persisted_identity_after_source_removal() {
    use factory_core::context::factory::infrastructure::rest_clients::azure_devops::{
        boards, review,
    };
    use factory_core::{AzureRepositoryScope, Factory, Settings};
    use serde_json::json;
    let actor = "33333333-3333-4333-8333-333333333333";
    let project = "11111111-1111-4111-8111-111111111111";
    let repo = "22222222-2222-4222-8222-222222222222";
    let scope = AzureRepositoryScope {
        project_id: project.into(),
        repository_id: repo.into(),
    };
    let repository =
        json!({"id":repo,"name":"My Repo","project":{"id":project,"name":"My Project"}});
    let settings: Settings = serde_json::from_value(json!({"source_connectors":[{"id":"a","label":"A","type":"azure_devops","account":actor,"token":"fixture","azure_devops":{"organization":"contoso","repositories":[scope],"boards":[scope]}}]})).unwrap();
    let source = &settings.source_connectors[0];
    let pr = json!({"pullRequestId":17,"repository":repository,"status":"active","title":"Review","description":"Body","sourceRefName":"refs/heads/feature","targetRefName":"refs/heads/main","reviewers":[{"id":actor,"vote":0}],"createdBy":{"id":actor}});
    let item = json!({"id":17,"rev":1,"fields":{"System.TeamProject":"My Project","System.CreatedBy":{"id":actor},"System.Title":"[AI] Fix bug","System.Description":"Body","System.WorkItemType":"Bug","System.State":"Ready"}});
    let states = json!({"value":[{"name":"Ready","category":"Proposed"}]});
    let review = review::candidate(source, &scope, &repository, &pr, &"a".repeat(40))
        .unwrap()
        .unwrap();
    let work_item = boards::candidate(source, &scope, &repository, &item, &states)
        .unwrap()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let credentials = Arc::new(common::MemoryCredentials::default());
    let factory = Factory::open_with_provider_apis(
        dir.path().into(),
        "http://127.0.0.1:1",
        "http://127.0.0.1:1",
        credentials.clone(),
    )
    .unwrap();
    factory.save_settings(settings).unwrap();
    let review_run = factory.enqueue(review).unwrap().unwrap();
    let item_run = factory.enqueue(work_item).unwrap().unwrap();
    let mut removed = factory.settings().unwrap();
    removed.source_connectors.clear();
    factory.save_settings(removed).unwrap();
    drop(factory);
    let reopened = Factory::open_with_provider_apis(
        dir.path().into(),
        "http://127.0.0.1:1",
        "http://127.0.0.1:1",
        credentials,
    )
    .unwrap();
    assert!(reopened.settings().unwrap().source_connectors.is_empty());
    for (run_id, expected) in [
        (
            review_run,
            "https://dev.azure.com/contoso/My%20Project/_git/My%20Repo/pullrequest/17",
        ),
        (
            item_run,
            "https://dev.azure.com/contoso/My%20Project/_workitems/edit/17",
        ),
    ] {
        let detail = reopened.run_detail(&run_id).unwrap();
        assert_eq!(detail.run.azure_resource_url().unwrap(), expected);
        for invalid in [
            expected.replace("https:", "http:"),
            expected.replace("dev.azure.com", "dev.azure.com.example.org"),
            expected.replace("dev.azure.com", "user:password@dev.azure.com"),
            expected.replace("dev.azure.com", "dev.azure.com:8443"),
            expected.replace("/contoso/", "/other/"),
            expected.replace("My%20Project", "Other"),
            expected.replace("/17", "/18"),
            format!("{expected}?redirect=https://example.org"),
            format!("{expected}#fragment"),
        ] {
            let mut run = detail.run.clone();
            run.url = invalid;
            assert!(run.azure_resource_url().is_err(), "accepted {}", run.url);
        }
        let mut run = detail.run.clone();
        run.trigger_id = "release".into();
        assert!(run.azure_resource_url().is_err());
        let mut run = detail.run.clone();
        run.azure_devops = None;
        assert!(run.azure_resource_url().is_err());
    }
}

#[tokio::test]
async fn azure_poll_respects_persisted_identity_deadline_before_auth_after_restart() {
    use factory_core::{Factory, Settings};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let actor = "33333333-3333-4333-8333-333333333333";
    let body = serde_json::json!({"authenticatedUser":{"id":actor},"authorizedUser":{"id":actor}})
        .to_string();
    let requests = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = requests.clone();
    let server = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut raw = vec![0; 4096];
            let n = socket.read(&mut raw).await.unwrap();
            assert!(String::from_utf8_lossy(&raw[..n]).contains("/contoso/_apis/connectionData"));
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let response = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nRetry-After: 60\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
            socket.write_all(response.as_bytes()).await.unwrap();
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let credentials = Arc::new(common::MemoryCredentials::default());
    let settings: Settings = serde_json::from_value(serde_json::json!({"source_connectors":[{"id":"a","label":"A","type":"azure_devops","account":actor,"token":"fixture","azure_devops":{"organization":"contoso","repositories":[{"project_id":"11111111-1111-4111-8111-111111111111","repository_id":"22222222-2222-4222-8222-222222222222"}]}}]})).unwrap();
    {
        let factory =
            Factory::open_with_provider_apis(dir.path().into(), &base, &base, credentials.clone())
                .unwrap();
        factory.save_settings(settings).unwrap();
        factory.poll_now().await.unwrap();
    }
    let factory =
        Factory::open_with_provider_apis(dir.path().into(), &base, &base, credentials).unwrap();
    factory.poll_now().await.unwrap();
    assert_eq!(requests.load(std::sync::atomic::Ordering::SeqCst), 1);
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
}

#[tokio::test]
async fn azure_poll_admits_once_per_head_across_profiles_and_restart() {
    use factory_core::{Factory, Settings};
    use serde_json::json;
    let actor = "33333333-3333-4333-8333-333333333333";
    let project = "11111111-1111-4111-8111-111111111111";
    let repo = "22222222-2222-4222-8222-222222222222";
    let head = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let repository =
        json!({"id":repo,"name":"My Repo","project":{"id":project,"name":"My Project"}});
    let pr = json!({"pullRequestId":17,"repository":repository,"status":"active","title":"Review","description":"Body","sourceRefName":"refs/heads/feature","targetRefName":"refs/heads/main","reviewers":[{"id":actor,"vote":0}],"createdBy":{"id":actor}});
    let next_head = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let fixture_head = next_head.clone();
    let (base, server) = common::azure_http::server(move |method, path, headers, _| {
        assert_eq!(method, "GET");
        assert!(headers.lines().any(|line| line == "authorization: Basic OmZpeHR1cmU="));
        assert!(!path.contains("/wit/"));
        let value = if path.contains("connectionData") {
            json!({"authenticatedUser":{"id":actor},"authorizedUser":{"id":actor}})
        } else if path.contains("pullrequests/17") {
            pr.clone()
        } else if path.contains("pullrequests?") {
            if path.contains("%24skip=0") {
                json!({"value":[{"pullRequestId":17}]})
            } else {
                json!({"value":[]})
            }
        } else if path.contains("/refs?") {
            json!({"value":[{"name":"refs/heads/feature","objectId":if fixture_head.load(std::sync::atomic::Ordering::SeqCst) {"eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee"} else {head}}]})
        } else {
            repository.clone()
        };
        (200, value, None)
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let credentials = Arc::new(common::MemoryCredentials::default());
    let source = |id: &str| json!({"id":id,"label":id,"type":"azure_devops","account":actor,"token":"fixture","azure_devops":{"organization":"contoso","repositories":[{"project_id":project,"repository_id":repo}]}});
    let settings: Settings =
        serde_json::from_value(json!({"source_connectors":[source("a"),source("b")]})).unwrap();
    {
        let factory =
            Factory::open_with_provider_apis(dir.path().into(), &base, &base, credentials.clone())
                .unwrap();
        factory.save_settings(settings).unwrap();
        factory.poll_now().await.unwrap();
        factory.poll_now().await.unwrap();
        let runs = factory.snapshot().unwrap().runs;
        assert_eq!(runs.len(), 1);
        assert!(runs[0].azure_devops.is_some());
        assert_eq!(
            factory.run_detail(&runs[0].id).unwrap().event.head_sha,
            head
        );
    }
    let factory =
        Factory::open_with_provider_apis(dir.path().into(), &base, &base, credentials).unwrap();
    factory.poll_now().await.unwrap();
    assert_eq!(factory.snapshot().unwrap().runs.len(), 1);
    let old = factory.snapshot().unwrap().runs[0].id.clone();
    factory.cancel(&old).unwrap();
    factory.delete_run(&old).unwrap();
    factory.poll_now().await.unwrap();
    assert!(factory.snapshot().unwrap().runs.is_empty());
    next_head.store(true, std::sync::atomic::Ordering::SeqCst);
    factory.poll_now().await.unwrap();
    assert_eq!(factory.snapshot().unwrap().runs.len(), 1);
    assert_eq!(
        factory
            .run_detail(&factory.snapshot().unwrap().runs[0].id)
            .unwrap()
            .event
            .head_sha,
        "e".repeat(40)
    );
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
}

#[tokio::test]
async fn azure_http_rate_deadline_write_failure_keeps_gate_closed() {
    use factory_core::context::factory::infrastructure::rest_clients::azure_devops::{
        AzureDevOps, AzurePollRead, AzureRateState, AzureRateStoreUnavailable, AzureReadRequest,
    };
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let actor = "33333333-3333-4333-8333-333333333333";
    let count = Arc::new(AtomicUsize::new(0));
    let requests = count.clone();
    let (api, server) = common::azure_http::server(move |_, _, _, _| {
        requests.fetch_add(1, Ordering::SeqCst);
        (
            200,
            json!({"authenticatedUser":{"id":actor},"authorizedUser":{"id":actor}}),
            Some(60),
        )
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(
        Store::open_with_credentials(dir.path(), Arc::new(common::MemoryCredentials::default()))
            .unwrap(),
    );
    store.db.lock().unwrap().execute_batch("CREATE TRIGGER reject_rate BEFORE INSERT ON observations WHEN NEW.key LIKE 'azure-rate-limit:contoso:%' BEGIN SELECT RAISE(FAIL,'fixture'); END;").unwrap();
    let state = Arc::new(AzureRateState::default());
    let client = AzureDevOps::with_base(
        "fixture",
        "contoso",
        actor,
        &api,
        store.clone(),
        state.clone(),
    )
    .unwrap();
    let error = match client.poll_read(&AzureReadRequest::Actor).await {
        Err(error) => error,
        Ok(_) => panic!("deadline write should fail closed"),
    };
    assert!(error.is::<AzureRateStoreUnavailable>());
    assert!(matches!(
        client.poll_read(&AzureReadRequest::Actor).await.unwrap(),
        AzurePollRead::Deferred { .. }
    ));
    assert_eq!(count.load(Ordering::SeqCst), 1);
    let independent =
        AzureDevOps::with_base("fixture", "other", actor, &api, store.clone(), state).unwrap();
    assert!(matches!(
        independent
            .poll_read(&AzureReadRequest::Actor)
            .await
            .unwrap(),
        AzurePollRead::Ready(_)
    ));
    store
        .db
        .lock()
        .unwrap()
        .execute_batch("DROP TRIGGER reject_rate;")
        .unwrap();
    assert!(matches!(
        client.poll_read(&AzureReadRequest::Actor).await.unwrap(),
        AzurePollRead::Deferred { .. }
    ));
    assert!(store
        .azure_rate_deadline(&AzureRateKey::new("contoso", actor).unwrap())
        .unwrap()
        .is_some());
    assert_eq!(count.load(Ordering::SeqCst), 2);
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
}

#[tokio::test]
async fn azure_poll_resumes_successful_rate_limited_pages_without_duplicate_admission() {
    use factory_core::{Factory, Settings};
    use serde_json::json;
    use std::{collections::HashMap, sync::Mutex, time::Duration};
    let actor = "33333333-3333-4333-8333-333333333333";
    let project = "11111111-1111-4111-8111-111111111111";
    let repo = "22222222-2222-4222-8222-222222222222";
    let head = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let repository = json!({"id":repo,"name":"Repo","project":{"id":project,"name":"Project"}});
    let pr = json!({"pullRequestId":17,"repository":repository,"status":"active","title":"Review","description":"Body","sourceRefName":"refs/heads/feature","targetRefName":"refs/heads/main","reviewers":[{"id":actor,"vote":0}],"createdBy":{"id":actor}});
    let counts = Arc::new(Mutex::new(HashMap::<String, usize>::new()));
    let recorded = counts.clone();
    let (api, server) = common::azure_http::server(move |method, path, _, _| {
        assert_eq!(method, "GET");
        let mut counts = recorded.lock().unwrap();
        let count = counts.entry(path.to_owned()).or_default();
        *count += 1;
        if path.contains("pullrequests?") && path.contains("%24skip=1") && *count == 1 {
            return (429, json!({"message":"limit"}), Some(0));
        }
        let value = if path.contains("connectionData") {
            json!({"authenticatedUser":{"id":actor},"authorizedUser":{"id":actor}})
        } else if path.contains("pullrequests/17") {
            pr.clone()
        } else if path.contains("pullrequests?") {
            if path.contains("%24skip=0") {
                json!({"value":[{"pullRequestId":17}]})
            } else {
                json!({"value":[]})
            }
        } else if path.contains("/refs?") {
            json!({"value":[{"name":"refs/heads/feature","objectId":head}]})
        } else {
            repository.clone()
        };
        (200, value, Some(0))
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let factory = Factory::open_with_provider_apis(
        dir.path().into(),
        &api,
        &api,
        Arc::new(common::MemoryCredentials::default()),
    )
    .unwrap();
    let settings:Settings=serde_json::from_value(json!({"source_connectors":[{"id":"a","label":"A","type":"azure_devops","account":actor,"token":"fixture","azure_devops":{"organization":"contoso","repositories":[{"project_id":project,"repository_id":repo}]}}]})).unwrap();
    factory.save_settings(settings).unwrap();
    let result = tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            factory.poll_now().await.unwrap();
            if !factory.snapshot().unwrap().runs.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
    })
    .await;
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
    result.unwrap();
    assert_eq!(factory.snapshot().unwrap().runs.len(), 1);
    let counts = counts.lock().unwrap();
    assert_eq!(counts.len(), 6);
    for (path, count) in counts.iter() {
        assert_eq!(
            *count,
            if path.contains("%24skip=1") { 2 } else { 1 },
            "{path}"
        );
    }
}

#[tokio::test]
async fn azure_transport_checks_exact_pat_identity_status_and_redirect() {
    use factory_core::context::factory::infrastructure::rest_clients::azure_devops::{
        AzureDevOps, AzureRateState, AzureReadRequest,
    };
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let actor = "33333333-3333-4333-8333-333333333333";
    let other = "44444444-4444-4444-8444-444444444444";
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(
        Store::open_with_credentials(dir.path(), Arc::new(common::MemoryCredentials::default()))
            .unwrap(),
    );
    for (status, authenticated, authorized) in [
        (200, other, actor),
        (200, actor, other),
        (401, actor, actor),
        (403, actor, actor),
    ] {
        let requests = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let recorded = requests.clone();
        let (api, server) = common::azure_http::server(move |method,path,headers,_| {
            recorded.fetch_add(1,std::sync::atomic::Ordering::SeqCst);
            assert_eq!(method,"GET");
            assert_eq!(path,"/contoso/_apis/connectionData");
            assert!(headers.lines().any(|line| line=="authorization: Basic OmZpeHR1cmU="));
            (status,json!({"authenticatedUser":{"id":authenticated},"authorizedUser":{"id":authorized}}),None)
        }).await;
        let client = AzureDevOps::with_base(
            "fixture",
            "contoso",
            actor,
            &api,
            store.clone(),
            Arc::new(AzureRateState::default()),
        )
        .unwrap();
        let error = client
            .poll_read(&AzureReadRequest::Actor)
            .await
            .err()
            .expect("identity or HTTP status rejected")
            .to_string();
        if status == 200 {
            assert!(error.contains("PAT identity does not match"), "{error}");
        } else {
            assert!(error.contains(&format!("HTTP {status}")), "{error}");
        }
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
        assert_eq!(requests.load(std::sync::atomic::Ordering::SeqCst), 1);
    }
    let destination = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let redirect = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", redirect.local_addr().unwrap());
    let location = format!("http://{}/leak", destination.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (mut socket, _) = redirect.accept().await.unwrap();
        let mut bytes = [0; 4096];
        let n = socket.read(&mut bytes).await.unwrap();
        assert!(String::from_utf8_lossy(&bytes[..n]).contains("authorization: Basic OmZpeHR1cmU="));
        socket.write_all(format!("HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
    });
    let client = AzureDevOps::with_base(
        "fixture",
        "contoso",
        actor,
        &base,
        store,
        Arc::new(AzureRateState::default()),
    )
    .unwrap();
    assert!(client.poll_read(&AzureReadRequest::Actor).await.is_err());
    server.await.unwrap();
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), destination.accept())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn azure_poll_discards_suspended_cursor_when_scope_and_credential_change() {
    use factory_core::{Factory, Settings};
    use serde_json::json;
    use std::{sync::Mutex, time::Duration};
    let actor = "33333333-3333-4333-8333-333333333333";
    let project = "11111111-1111-4111-8111-111111111111";
    let old_repo = "22222222-2222-4222-8222-222222222222";
    let new_repo = "44444444-4444-4444-8444-444444444444";
    let requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let recorded = requests.clone();
    let (api, server) = common::azure_http::server(move |method, path, headers, _| {
        assert_eq!(method, "GET");
        let mut rows = recorded.lock().unwrap();
        rows.push(path.into());
        let first = rows.len() == 1;
        if first {
            assert!(headers
                .lines()
                .any(|line| line == "authorization: Basic OmZpeHR1cmU="));
        } else {
            assert!(headers
                .lines()
                .any(|line| line == "authorization: Basic OnJvdGF0ZWQ="));
            assert!(!path.contains(old_repo));
        }
        let body = if path.contains("connectionData") {
            json!({"authenticatedUser":{"id":actor},"authorizedUser":{"id":actor}})
        } else if path.contains("pullrequests?") {
            json!({"value":[]})
        } else {
            assert!(path.contains(new_repo));
            json!({"id":new_repo,"name":"New","project":{"id":project,"name":"Project"}})
        };
        (200, body, first.then_some(0))
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let factory = Factory::open_with_provider_apis(
        dir.path().into(),
        &api,
        &api,
        Arc::new(common::MemoryCredentials::default()),
    )
    .unwrap();
    let mut settings:Settings=serde_json::from_value(json!({"source_connectors":[{"id":"a","label":"A","type":"azure_devops","account":actor,"token":"fixture","azure_devops":{"organization":"contoso","repositories":[{"project_id":project,"repository_id":old_repo}]}}]})).unwrap();
    factory.save_settings(settings.clone()).unwrap();
    factory.poll_now().await.unwrap();
    assert_eq!(requests.lock().unwrap().len(), 1);
    settings.source_connectors[0].token = Some("rotated".into());
    settings.source_connectors[0]
        .azure_devops
        .as_mut()
        .unwrap()
        .repositories[0]
        .repository_id = new_repo.into();
    factory.save_settings(settings).unwrap();
    factory.poll_now().await.unwrap();
    assert_eq!(requests.lock().unwrap().len(), 1);
    tokio::time::sleep(Duration::from_millis(330)).await;
    factory.poll_now().await.unwrap();
    {
        let recorded = requests.lock().unwrap();
        assert_eq!(recorded.len(), 4);
        assert!(recorded[1].contains("connectionData"));
        assert!(recorded[2].contains(new_repo));
    }
    assert!(factory.snapshot().unwrap().runs.is_empty());
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
}

#[tokio::test]
async fn azure_boards_poll_resumes_wiql_and_deduplicates_after_deletion() {
    use factory_core::{Factory, Settings};
    use serde_json::json;
    use std::{
        sync::{
            atomic::{AtomicBool, Ordering},
            Mutex,
        },
        time::{Duration, Instant},
    };
    let actor = "33333333-3333-4333-8333-333333333333";
    let project = "11111111-1111-4111-8111-111111111111";
    let repo = "22222222-2222-4222-8222-222222222222";
    let repository = json!({"id":repo,"name":"Repo","project":{"id":project,"name":"Project"}});
    let item = json!({"id":17,"rev":1,"fields":{"System.TeamProject":"Project","System.CreatedBy":{"id":actor},"System.Title":"[AI] Fix bug","System.Description":"Body","System.WorkItemType":"Bug","System.State":"Ready"}});
    let times = Arc::new(Mutex::new(Vec::<(String, Instant)>::new()));
    let recorded = times.clone();
    let limited = Arc::new(AtomicBool::new(true));
    let rate = limited.clone();
    let rejected = Arc::new(AtomicBool::new(false));
    let reject = rejected.clone();
    let (api, server) = common::azure_http::server(move |method, path, _, body| {
        let now = Instant::now();
        let limit = rate.load(Ordering::SeqCst);
        let mut rows = recorded.lock().unwrap();
        if limit {
            if let Some((_, last)) = rows.last() {
                assert!(
                    now.duration_since(*last) >= Duration::from_millis(290),
                    "premature polling HTTP"
                );
            }
        }
        let key = if path.contains("/wiql?") {
            assert_eq!(method, "POST");
            body["query"].as_str().unwrap().to_owned()
        } else {
            assert_eq!(method, "GET");
            path.into()
        };
        rows.push((key.clone(), now));
        if path.contains("/wiql?") && key.contains("> 17") && !reject.swap(true, Ordering::SeqCst) {
            return (429, json!({}), Some(0));
        }
        let result = if path.contains("connectionData") {
            json!({"authenticatedUser":{"id":actor},"authorizedUser":{"id":actor}})
        } else if path.contains("/wiql?") {
            if key.contains("> 0") {
                json!({"workItems":[{"id":17}]})
            } else {
                json!({"workItems":[]})
            }
        } else if path.contains("/workitemtypes/") {
            json!({"value":[{"name":"Ready","category":"Proposed"}]})
        } else if path.contains("/workitems/") {
            item.clone()
        } else {
            assert!(!path.contains("pullrequests"));
            repository.clone()
        };
        (200, result, limit.then_some(0))
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let creds = Arc::new(common::MemoryCredentials::default());
    let mut settings:Settings=serde_json::from_value(json!({"source_connectors":[{"id":"a","label":"A","type":"azure_devops","account":actor,"token":"fixture","azure_devops":{"organization":"contoso","repositories":[{"project_id":project,"repository_id":repo}],"boards":[{"project_id":project,"repository_id":repo}]}}]})).unwrap();
    settings
        .flows
        .iter_mut()
        .filter(|f| f.id != "new_issue")
        .for_each(|f| f.enabled = false);
    let factory =
        Factory::open_with_provider_apis(dir.path().into(), &api, &api, creds.clone()).unwrap();
    factory.save_settings(settings.clone()).unwrap();
    tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            factory.poll_now().await.unwrap();
            if !factory.snapshot().unwrap().runs.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(times.lock().unwrap().len(), 7);
    let run = factory.snapshot().unwrap().runs.pop().unwrap();
    assert_eq!(run.number, 17);
    factory.cancel(&run.id).unwrap();
    factory.delete_run(&run.id).unwrap();
    drop(factory);
    let factory = Factory::open_with_provider_apis(dir.path().into(), &api, &api, creds).unwrap();
    let mut second = settings.source_connectors[0].clone();
    second.id = "b".into();
    second.label = "B".into();
    settings.source_connectors.push(second);
    factory.save_settings(settings).unwrap();
    limited.store(false, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(330)).await;
    factory.poll_now().await.unwrap();
    assert!(factory.snapshot().unwrap().runs.is_empty());
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
}

#[tokio::test]
async fn azure_poll_keeps_other_identity_active_and_rejects_unmapped_fork() {
    use factory_core::{Factory, Settings};
    use serde_json::json;
    use std::{sync::Mutex, time::Duration};
    let actor = "33333333-3333-4333-8333-333333333333";
    let other = "44444444-4444-4444-8444-444444444444";
    let project = "11111111-1111-4111-8111-111111111111";
    let repo = "22222222-2222-4222-8222-222222222222";
    let fork = "55555555-5555-4555-8555-555555555555";
    let requests = Arc::new(Mutex::new(Vec::<(bool, String)>::new()));
    let recorded = requests.clone();
    let (api,server)=common::azure_http::server(move |method,path,headers,_| {
        let limited=headers.lines().any(|line|line=="authorization: Basic OmZpeHR1cmU=");
        recorded.lock().unwrap().push((limited,path.into()));
        assert!(limited || headers.lines().any(|line|line=="authorization: Basic OmluZGVwZW5kZW50"));
        assert_eq!(method,"GET");
        assert!(!path.contains(fork));
        assert!(!path.contains("/refs?"));
        let authenticated=if limited {actor}else{other};
        let repository=json!({"id":repo,"name":"Repo","project":{"id":project,"name":"Project"}});
        let value=if path.contains("connectionData"){json!({"authenticatedUser":{"id":authenticated},"authorizedUser":{"id":authenticated}})}
        else if path.contains("pullrequests/17"){json!({"pullRequestId":17,"repository":repository,"status":"active","title":"Review","description":"Body","sourceRefName":"refs/heads/feature","targetRefName":"refs/heads/main","reviewers":[{"id":authenticated,"vote":0}],"createdBy":{"id":authenticated},"forkSource":{"name":"refs/heads/feature","repository":{"id":fork,"project":{"id":project}}}})}
        else if path.contains("pullrequests?"){if path.contains("%24skip=0"){json!({"value":[{"pullRequestId":17}]})}else{json!({"value":[]})}}
        else {repository};
        (200,value,limited.then_some(60))
    }).await;
    let dir = tempfile::tempdir().unwrap();
    let creds = Arc::new(common::MemoryCredentials::default());
    let source = |id: &str, account: &str, token: &str| json!({"id":id,"label":id,"type":"azure_devops","account":account,"token":token,"azure_devops":{"organization":"contoso","repositories":[{"project_id":project,"repository_id":repo}]}});
    let settings: Settings = serde_json::from_value(
        json!({"source_connectors":[source("a",actor,"fixture"),source("b",other,"independent")]}),
    )
    .unwrap();
    let factory =
        Factory::open_with_provider_apis(dir.path().into(), &api, &api, creds.clone()).unwrap();
    factory.save_settings(settings).unwrap();
    tokio::time::timeout(Duration::from_secs(3), factory.poll_now())
        .await
        .unwrap()
        .unwrap();
    assert!(factory.snapshot().unwrap().runs.is_empty());
    drop(factory);
    let factory = Factory::open_with_provider_apis(dir.path().into(), &api, &api, creds).unwrap();
    tokio::time::timeout(Duration::from_secs(3), factory.poll_now())
        .await
        .unwrap()
        .unwrap();
    assert!(factory.snapshot().unwrap().runs.is_empty());
    {
        let rows = requests.lock().unwrap();
        assert_eq!(rows.iter().filter(|(limited, _)| *limited).count(), 1);
        assert_eq!(
            rows.iter()
                .filter(|(limited, path)| !*limited && path.contains("pullrequests/17"))
                .count(),
            2
        );
    }
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
}

#[tokio::test]
async fn azure_admission_rechecks_activation_during_scan_and_on_direct_retry() {
    use factory_core::{
        context::factory::infrastructure::rest_clients::azure_devops::review::candidate,
        AzureRepositoryScope, Factory, Settings,
    };
    use serde_json::json;
    use std::sync::{Mutex, Weak};
    let actor = "33333333-3333-4333-8333-333333333333";
    let project = "11111111-1111-4111-8111-111111111111";
    let repo = "22222222-2222-4222-8222-222222222222";
    let head = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let scope = AzureRepositoryScope {
        project_id: project.into(),
        repository_id: repo.into(),
    };
    let repository = json!({"id":repo,"name":"Repo","project":{"id":project,"name":"Project"}});
    let pr = json!({"pullRequestId":17,"repository":repository,"status":"active","title":"Review","description":"Body","sourceRefName":"refs/heads/feature","targetRefName":"refs/heads/main","reviewers":[{"id":actor,"vote":0}],"createdBy":{"id":actor}});
    let shared = Arc::new(Mutex::new(Weak::<Factory>::new()));
    let factory_ref = shared.clone();
    let fixture_repo = repository.clone();
    let fixture_pr = pr.clone();
    let (api, server) = common::azure_http::server(move |method, path, _, _| {
        assert_eq!(method, "GET");
        let body = if path.contains("connectionData") {
            json!({"authenticatedUser":{"id":actor},"authorizedUser":{"id":actor}})
        } else if path.contains("pullrequests/17") {
            fixture_pr.clone()
        } else if path.contains("pullrequests?") {
            if path.contains("%24skip=0") {
                json!({"value":[{"pullRequestId":17}]})
            } else {
                json!({"value":[]})
            }
        } else if path.contains("/refs?") {
            let factory = factory_ref.lock().unwrap().upgrade().unwrap();
            let mut settings = factory.settings().unwrap();
            settings
                .flows
                .iter_mut()
                .find(|f| f.id == "pr_review")
                .unwrap()
                .enabled = false;
            factory.save_settings(settings).unwrap();
            json!({"value":[{"name":"refs/heads/feature","objectId":head}]})
        } else {
            fixture_repo.clone()
        };
        (200, body, None)
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let factory = Factory::open_with_provider_apis(
        dir.path().into(),
        &api,
        &api,
        Arc::new(common::MemoryCredentials::default()),
    )
    .unwrap();
    *shared.lock().unwrap() = Arc::downgrade(&factory);
    let settings:Settings=serde_json::from_value(json!({"source_connectors":[{"id":"a","label":"A","type":"azure_devops","account":actor,"token":"fixture","azure_devops":{"organization":"contoso","repositories":[scope]}}]})).unwrap();
    let event = candidate(
        &settings.source_connectors[0],
        &scope,
        &repository,
        &pr,
        head,
    )
    .unwrap()
    .unwrap();
    factory.save_settings(settings.clone()).unwrap();
    factory.poll_now().await.unwrap();
    assert!(factory.snapshot().unwrap().runs.is_empty());
    assert!(factory.enqueue(event.clone()).unwrap().is_none());
    factory.save_settings(settings).unwrap();
    let run = factory.enqueue(event).unwrap().unwrap();
    factory.cancel(&run).unwrap();
    let mut disabled = factory.settings().unwrap();
    disabled
        .flows
        .iter_mut()
        .find(|f| f.id == "pr_review")
        .unwrap()
        .enabled = false;
    factory.save_settings(disabled).unwrap();
    assert!(factory.retry(&run).is_err());
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
}

#[tokio::test]
async fn azure_partial_poll_preserves_pending_review_and_isolates_other_sources() {
    use factory_core::{Factory, Settings};
    use serde_json::json;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex,
    };
    let actor = "33333333-3333-4333-8333-333333333333";
    let project = "11111111-1111-4111-8111-111111111111";
    let repo = "22222222-2222-4222-8222-222222222222";
    let phase = Arc::new(AtomicUsize::new(0));
    let fixture_phase = phase.clone();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let recorded = requests.clone();
    let (api, server) = common::azure_http::server(move |method,path,headers,_| {
        recorded.lock().unwrap().push((path.to_owned(),headers.lines().find(|line|line.starts_with("authorization: ")).unwrap_or_default().to_owned()));
        assert_eq!(method,"GET");
        let phase = fixture_phase.load(Ordering::SeqCst);
        if path == "/user" {
            return (200,json!({"login":"alice"}),None);
        }
        let issue = json!({"number":17,"title":"[AI] GitHub","body":"Body","state":"open","user":{"login":"alice"},"repository_url":"https://api.github.com/repos/acme/repo","html_url":"https://github.com/acme/repo/issues/17"});
        if path.starts_with("/search/issues") {
            return (200,json!({"total_count":1,"incomplete_results":false,"items": if phase > 0 {vec![issue]} else {vec![]}}),None);
        }
        if path == "/repos/acme/repo/issues/17" { return (200,issue,None); }
        if headers.lines().any(|line| line == "authorization: Basic OmxpbWl0ZWQ=") {
            assert_eq!(path,"/contoso/_apis/connectionData");
            return (429,json!({}),Some(60));
        }
        assert!(headers.lines().any(|line| line == "authorization: Basic OmZpeHR1cmU="));
        let limited = path.starts_with("/contoso/");
        let org = if limited {"contoso"} else {"other"};
        assert!(path.starts_with(&format!("/{org}/")));
        let repository = json!({"id":repo,"name":"Repo","project":{"id":project,"name":"Project"}});
        let pr = json!({"pullRequestId":17,"repository":repository,"status":"active","title":"Review","description":"Body","sourceRefName":"refs/heads/feature","targetRefName":"refs/heads/main","reviewers":[{"id":actor,"vote":0}],"createdBy":{"id":actor}});
        let value = if path.contains("connectionData") {
            json!({"authenticatedUser":{"id":actor},"authorizedUser":{"id":actor}})
        } else if path.contains("pullrequests/17") {pr}
        else if path.contains("pullrequests?") {
            if path.contains("%24skip=0") {
                json!({"value":if limited || phase > 0 {vec![json!({"pullRequestId":17})]} else {vec![]}})
            } else if limited && phase == 1 {
                return (500,json!({}),None);
            } else {json!({"value":[]})}
        } else if path.contains("/refs?") {
            json!({"value":[{"name":"refs/heads/feature","objectId":if limited && phase == 2 {"b".repeat(40)} else {"a".repeat(40)}}]})
        } else {repository};
        (200,value,None)
    }).await;
    let dir = tempfile::tempdir().unwrap();
    let factory = Factory::open_with_provider_apis(
        dir.path().into(),
        &api,
        &api,
        Arc::new(common::MemoryCredentials::default()),
    )
    .unwrap();
    let source = |org: &str| json!({"id":org,"label":org,"type":"azure_devops","account":actor,"token":"fixture","azure_devops":{"organization":org,"repositories":[{"project_id":project,"repository_id":repo}]}});
    let settings: Settings = serde_json::from_value(json!({"source_connectors":[source("contoso"),source("other"),{"id":"limited","label":"Limited","type":"azure_devops","account":"44444444-4444-4444-8444-444444444444","token":"limited","azure_devops":{"organization":"contoso","repositories":[{"project_id":project,"repository_id":repo}]}},{"id":"github","label":"Github","type":"github_issues","account":"alice","owners":["acme"],"authors":["alice"],"reviewers":[],"token":"github-fixture"}]})).unwrap();
    factory.save_settings(settings).unwrap();
    factory.poll_now().await.unwrap();
    let initial = factory.snapshot().unwrap().runs;
    assert_eq!(initial.len(), 1);
    let old = initial[0].id.clone();
    phase.store(1, Ordering::SeqCst);
    assert!(factory
        .poll_now()
        .await
        .unwrap_err()
        .to_string()
        .contains("HTTP 500"));
    let runs = factory.snapshot().unwrap().runs;
    assert_eq!(runs.len(), 3);
    assert_eq!(runs.iter().find(|r| r.id == old).unwrap().status, "queued");
    let other = runs
        .iter()
        .find(|r| r.origin_token_profile_id.as_deref() == Some("other"))
        .unwrap();
    let other_id = other.id.clone();
    assert!(other.url.starts_with("https://dev.azure.com/other/"));
    assert!(runs
        .iter()
        .any(|r| r.repository == "acme/repo" && r.number == 17));
    phase.store(2, Ordering::SeqCst);
    factory.poll_now().await.unwrap();
    factory.poll_now().await.unwrap();
    let runs = factory.snapshot().unwrap().runs;
    assert_eq!(runs.len(), 4);
    assert_eq!(
        runs.iter().find(|r| r.id == old).unwrap().status,
        "cancelled"
    );
    assert_eq!(
        runs.iter().find(|r| r.id == other_id).unwrap().status,
        "queued"
    );
    assert!(runs.iter().any(|r| r.id != old
        && r.url.starts_with("https://dev.azure.com/contoso/")
        && r.status == "queued"));
    {
        let rows = requests.lock().unwrap();
        assert!(rows.iter().any(|(path, auth)| path.starts_with("/contoso/")
            && path.contains("%24skip=1")
            && auth == "authorization: Basic OmZpeHR1cmU="));
        assert_eq!(
            rows.iter()
                .filter(|(_, auth)| auth == "authorization: Basic OmxpbWl0ZWQ=")
                .count(),
            1
        );
        assert!(rows
            .iter()
            .any(|(path, auth)| path.starts_with("/search/issues")
                && auth == "authorization: Bearer github-fixture"));
    }
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
}

#[tokio::test]
async fn azure_invalid_later_candidate_preserves_obsolete_pending_run() {
    use factory_core::{Factory, Settings};
    use serde_json::json;
    use std::sync::atomic::{AtomicBool, Ordering};
    let actor = "33333333-3333-4333-8333-333333333333";
    let project = "11111111-1111-4111-8111-111111111111";
    let repo = "22222222-2222-4222-8222-222222222222";
    let changed = Arc::new(AtomicBool::new(false));
    let phase = changed.clone();
    let (api, server) = common::azure_http::server(move |_, path, _, _| {
        let changed = phase.load(Ordering::SeqCst);
        let repository = json!({"id":repo,"name":if changed {"fixture-pat"} else {"Repo"},"project":{"id":project,"name":"Project"}});
        let value = if path.contains("connectionData") {
            json!({"authenticatedUser":{"id":actor},"authorizedUser":{"id":actor}})
        } else if path.contains("pullrequests/17") || path.contains("pullrequests/18") {
            let number = if path.contains("pullrequests/17") {17} else {18};
            json!({"pullRequestId":number,"repository":repository,"status":"active","title":"Review","sourceRefName":"refs/heads/feature","targetRefName":"refs/heads/main","reviewers":if changed && number==17 {vec![]} else {vec![json!({"id":actor,"vote":0})]},"createdBy":{"id":actor}})
        } else if path.contains("pullrequests?") {
            json!({"value":if path.contains("%24skip=0") {if changed {vec![json!({"pullRequestId":17}),json!({"pullRequestId":18})]} else {vec![json!({"pullRequestId":17})]}} else {vec![]}})
        } else if path.contains("/refs?") {
            json!({"value":[{"name":"refs/heads/feature","objectId":"a".repeat(40)}]})
        } else {repository};
        (200,value,None)
    }).await;
    let dir = tempfile::tempdir().unwrap();
    let factory = Factory::open_with_provider_apis(
        dir.path().into(),
        &api,
        &api,
        Arc::new(common::MemoryCredentials::default()),
    )
    .unwrap();
    let settings: Settings = serde_json::from_value(json!({"source_connectors":[{"id":"a","label":"A","type":"azure_devops","account":actor,"token":"fixture-pat","azure_devops":{"organization":"contoso","repositories":[{"project_id":project,"repository_id":repo}]}}]})).unwrap();
    factory.save_settings(settings).unwrap();
    factory.poll_now().await.unwrap();
    let old = factory.snapshot().unwrap().runs[0].id.clone();
    changed.store(true, Ordering::SeqCst);
    assert!(factory
        .poll_now()
        .await
        .unwrap_err()
        .to_string()
        .contains("credential"));
    let runs = factory.snapshot().unwrap().runs;
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].id, old);
    assert_eq!(runs[0].status, "queued");
    let count: i64 = rusqlite::Connection::open(dir.path().join("factory.sqlite3"))
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM observations WHERE key LIKE 'azure-consumed:%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
}

#[tokio::test]
async fn azure_transport_rejects_reflected_credentials_in_dynamic_read_urls() {
    use factory_core::{
        context::factory::infrastructure::rest_clients::azure_devops::{
            AzureDevOps, AzureRateState, AzureReadRequest,
        },
        AzureRepositoryScope,
    };
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let actor = "33333333-3333-4333-8333-333333333333";
    let scope = AzureRepositoryScope {
        project_id: "11111111-1111-4111-8111-111111111111".into(),
        repository_id: "22222222-2222-4222-8222-222222222222".into(),
    };
    let requests = Arc::new(AtomicUsize::new(0));
    let recorded = requests.clone();
    let (api, server) = common::azure_http::server(move |_, _, _, _| {
        recorded.fetch_add(1, Ordering::SeqCst);
        (200, json!({"value":[]}), None)
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(
        Store::open_with_credentials(dir.path(), Arc::new(common::MemoryCredentials::default()))
            .unwrap(),
    );
    // Reserved URL characters exercise the checks prior to percent-encoding.
    let pat = "fixture+p%at";
    let client = AzureDevOps::with_base(
        pat,
        "contoso",
        actor,
        &api,
        store,
        Arc::new(AzureRateState::default()),
    )
    .unwrap();
    let mut errors = Vec::new();
    for request in [
        AzureReadRequest::RefPage(scope.clone(), format!("refs/heads/{pat}"), None),
        AzureReadRequest::ItemStates(scope.clone(), format!("Bug {pat}")),
        AzureReadRequest::RefPage(
            scope.clone(),
            "refs/heads/feature".into(),
            Some(format!("cursor-{pat}")),
        ),
    ] {
        errors.push(
            client
                .poll_read(&request)
                .await
                .err()
                .map(|e| e.to_string()),
        );
    }
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
    assert_eq!(requests.load(Ordering::SeqCst), 0);
    assert!(errors.iter().all(|e| e
        .as_ref()
        .is_some_and(|e| e.contains("credential") && !e.contains(pat))));
}

#[tokio::test]
async fn azure_poll_rejects_credentials_reflected_from_provider_responses() {
    use factory_core::{Factory, Settings};
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let actor = "33333333-3333-4333-8333-333333333333";
    let project = "11111111-1111-4111-8111-111111111111";
    let repo = "22222222-2222-4222-8222-222222222222";
    let pat = "fixture-reflected-pat";
    for scenario in ["ref", "kind", "continuation"] {
        let leaked = Arc::new(AtomicUsize::new(0));
        let recorded = leaked.clone();
        let (api, server) = common::azure_http::server_with_continuation(move |_, path, _, body| {
            if path.contains(pat) {
                recorded.fetch_add(1, Ordering::SeqCst);
                return (400, json!({}), None, None);
            }
            let repository = json!({"id":repo,"name":"Repo","project":{"id":project,"name":"Project"}});
            let value = if path.contains("connectionData") {
                json!({"authenticatedUser":{"id":actor},"authorizedUser":{"id":actor}})
            } else if path.contains("/wiql?") {
                if body["query"].as_str().unwrap().contains("> 0") {json!({"workItems":[{"id":17}]})} else {json!({"workItems":[]})}
            } else if path.contains("/workitems/17") {
                json!({"id":17,"rev":1,"fields":{"System.TeamProject":"Project","System.CreatedBy":{"id":actor},"System.Title":"[AI] Fix","System.WorkItemType":pat,"System.State":"Ready"}})
            } else if path.contains("/pullrequests/17") {
                json!({"pullRequestId":17,"repository":repository,"status":"active","title":"Review","sourceRefName":if scenario=="ref" {format!("refs/heads/{pat}")} else {"refs/heads/feature".into()},"targetRefName":"refs/heads/main","reviewers":[{"id":actor,"vote":0}],"createdBy":{"id":actor}})
            } else if path.contains("/pullrequests?") {
                if path.contains("%24skip=0") {json!({"value":[{"pullRequestId":17}]})} else {json!({"value":[]})}
            } else if path.contains("/refs?") {
                return (200,json!({"value":[]}),None,Some(pat.into()));
            } else {repository};
            (200,value,None,None)
        }).await;
        let dir = tempfile::tempdir().unwrap();
        let factory = Factory::open_with_provider_apis(
            dir.path().into(),
            &api,
            &api,
            Arc::new(common::MemoryCredentials::default()),
        )
        .unwrap();
        let scope = json!({"project_id":project,"repository_id":repo});
        let mut settings: Settings = serde_json::from_value(json!({"source_connectors":[{"id":"a","label":"A","type":"azure_devops","account":actor,"token":pat,"azure_devops":{"organization":"contoso","repositories":[scope],"boards":if scenario=="kind" {vec![scope.clone()]} else {vec![]}}}]})).unwrap();
        for flow in &mut settings.flows {
            flow.enabled = flow.id
                == if scenario == "kind" {
                    "new_issue"
                } else {
                    "pr_review"
                };
        }
        factory.save_settings(settings).unwrap();
        let result = factory.poll_now().await;
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
        assert_eq!(leaked.load(Ordering::SeqCst), 0, "{scenario}");
        let error = result.unwrap_err().to_string();
        assert!(
            error.contains("credential") && !error.contains(pat),
            "{scenario}: {error}"
        );
        assert!(factory.snapshot().unwrap().runs.is_empty());
    }
}

#[tokio::test]
async fn azure_poll_rejects_inconsistent_pr_and_ref_pages() {
    use factory_core::{Factory, Settings};
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let actor = "33333333-3333-4333-8333-333333333333";
    let project = "11111111-1111-4111-8111-111111111111";
    let repo = "22222222-2222-4222-8222-222222222222";
    let repository = json!({"id":repo,"name":"Repo","project":{"id":project,"name":"Project"}});
    let pr = json!({"pullRequestId":17,"repository":repository,"status":"active","title":"Review","description":"Body","sourceRefName":"refs/heads/feature","targetRefName":"refs/heads/main","reviewers":[{"id":actor,"vote":0}],"createdBy":{"id":actor}});
    let phase = Arc::new(AtomicUsize::new(0));
    let current = phase.clone();
    let (api, server) = common::azure_http::server(move |method,path,_,_| {
        assert_eq!(method,"GET");
        let body = if path.contains("connectionData") {
            json!({"authenticatedUser":{"id":actor},"authorizedUser":{"id":actor}})
        } else if path.contains("pullrequests/17") {
            pr.clone()
        } else if path.contains("pullrequests?") {
            if path.contains("%24skip=0") {
                json!({"count":if current.load(Ordering::SeqCst)==0 {2} else {1},"value":[{"pullRequestId":17}]})
            } else {
                json!({"count":0,"value":[]})
            }
        } else if path.contains("/refs?") {
            json!({"count":if current.load(Ordering::SeqCst)==1 {2} else {1},"value":[{"name":"refs/heads/feature","objectId":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}]})
        } else {
            repository.clone()
        };
        (200,body,None)
    }).await;
    let dir = tempfile::tempdir().unwrap();
    let factory = Factory::open_with_provider_apis(
        dir.path().into(),
        &api,
        &api,
        Arc::new(common::MemoryCredentials::default()),
    )
    .unwrap();
    let settings: Settings = serde_json::from_value(json!({"source_connectors":[{"id":"a","label":"A","type":"azure_devops","account":actor,"token":"fixture","azure_devops":{"organization":"contoso","repositories":[{"project_id":project,"repository_id":repo}]}}]})).unwrap();
    factory.save_settings(settings).unwrap();
    for attempt in 0..3 {
        phase.store(attempt, Ordering::SeqCst);
        let result = factory.poll_now().await;
        if attempt < 2 {
            assert!(result.unwrap_err().to_string().contains("collection count"));
        } else {
            result.unwrap();
        }
        assert_eq!(
            factory.snapshot().unwrap().runs.len(),
            usize::from(attempt == 2)
        );
    }
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
}
