mod common;
use factory_core::context::factory::infrastructure::repositories::store::Store;
use factory_core::*;
use rusqlite::Connection;
use std::sync::Arc;

#[tokio::test]
async fn source_secret_is_private_and_resolved_only_by_id() {
    let dir = tempfile::tempdir().unwrap();
    let credentials = Arc::new(common::MemoryCredentials::default());
    let store = Store::open_with_credentials(dir.path(), credentials).unwrap();
    let mut settings = Settings::default();
    settings.source_connectors.push(SourceConnector {
        id: "src-work".into(),
        label: "Work".into(),
        account: "alice".into(),
        token: Some("fixture-source-secret".into()),
        ..Default::default()
    });
    store.save_settings(&settings).unwrap();
    assert_eq!(
        store.token_for_source("src-work").await.unwrap(),
        "fixture-source-secret"
    );
    assert!(store.token_for_source("alice").await.is_err());
    let public = store.public_settings().unwrap();
    assert!(public.source_connectors[0].has_token);
    assert!(public.source_connectors[0].token.is_none());
    let db = Connection::open(dir.path().join("factory.sqlite3")).unwrap();
    let raw: String = db
        .query_row("SELECT json FROM settings", [], |r| r.get(0))
        .unwrap();
    assert!(!raw.contains("fixture-source-secret"));
}

#[tokio::test]
async fn legacy_metadata_and_secret_refs_are_retired_without_hydration_or_id_reuse() {
    let dir = tempfile::tempdir().unwrap();
    let c = Arc::new(common::MemoryCredentials::default());
    c.values
        .lock()
        .unwrap()
        .insert("legacy-reference".into(), "old-keychain-fixture".into());
    let db = Connection::open(dir.path().join("factory.sqlite3")).unwrap();
    db.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE settings(id INTEGER PRIMARY KEY,json TEXT NOT NULL); CREATE TABLE credential_refs(profile_id TEXT PRIMARY KEY,account TEXT NOT NULL,reference TEXT NOT NULL UNIQUE);").unwrap();
    let raw = serde_json::json!({"max_concurrent":7,"token_profiles":[{"id":"same","label":false,"token":"old-plaintext-fixture"}],"owners":null,"authors":true,"reviewers":42});
    db.execute("INSERT INTO settings VALUES(1,?1)", [raw.to_string()])
        .unwrap();
    db.execute(
        "INSERT INTO credential_refs VALUES('same','alice','legacy-reference')",
        [],
    )
    .unwrap();
    drop(db);
    c.fail_get.store(true, std::sync::atomic::Ordering::SeqCst);
    for _ in 0..2 {
        let store = Store::open_with_credentials(dir.path(), c.clone()).unwrap();
        assert_eq!(store.public_settings().unwrap().max_concurrent, 7);
        assert!(store
            .public_settings()
            .unwrap()
            .source_connectors
            .is_empty());
        assert!(store.token_for_source("same").await.is_err());
    }
    assert!(c.gets.lock().unwrap().is_empty());
    assert!(c.values.lock().unwrap().is_empty());
    let store = Store::open_with_credentials(dir.path(), c.clone()).unwrap();
    let mut s = store.public_settings().unwrap();
    s.source_connectors.push(SourceConnector {
        id: "same".into(),
        label: "New".into(),
        account: "alice".into(),
        has_token: true,
        ..Default::default()
    });
    assert!(store.save_settings(&s).is_err());
    assert!(store
        .public_settings()
        .unwrap()
        .source_connectors
        .is_empty());
    for name in [
        "factory.sqlite3",
        "factory.sqlite3-wal",
        "factory.sqlite3-shm",
    ] {
        if let Ok(bytes) = std::fs::read(dir.path().join(name)) {
            assert!(
                !bytes
                    .windows("old-plaintext-fixture".len())
                    .any(|v| v == b"old-plaintext-fixture"),
                "{name}"
            );
        }
    }
}
#[tokio::test]
async fn same_login_tokens_rotate_independently_and_deleted_sources_cannot_resolve() {
    let dir = tempfile::tempdir().unwrap();
    let c = Arc::new(common::MemoryCredentials::default());
    let store = Store::open_with_credentials(dir.path(), c.clone()).unwrap();
    let mut s = Settings::default();
    for (id, token) in [("a", "fixture-a"), ("b", "fixture-b")] {
        s.source_connectors.push(SourceConnector {
            id: id.into(),
            label: id.into(),
            account: "alice".into(),
            token: Some(token.into()),
            ..Default::default()
        });
    }
    store.save_settings(&s).unwrap();
    assert_eq!(store.token_for_source("b").await.unwrap(), "fixture-b");
    let mut public = store.public_settings().unwrap();
    public.source_connectors[0].label = "Renamed".into();
    store.save_settings(&public).unwrap();
    assert_eq!(store.token_for_source("a").await.unwrap(), "fixture-a");
    public.source_connectors[0].account = "bob".into();
    assert!(store.save_settings(&public).is_err());
    public.source_connectors[0].token = Some("fixture-rotated".into());
    store.save_settings(&public).unwrap();
    assert_eq!(
        store.token_for_source("a").await.unwrap(),
        "fixture-rotated"
    );
    assert_eq!(store.token_for_source("b").await.unwrap(), "fixture-b");
    public.source_connectors.retain(|s| s.id != "a");
    store.save_settings(&public).unwrap();
    assert!(store.token_for_source("a").await.is_err());
}

#[test]
fn diagnostic_formatting_never_exposes_source_tokens() {
    let source = SourceConnector {
        id: "src-a".into(),
        label: "Work".into(),
        account: "alice".into(),
        token: Some("PRIVATE_DEBUG_SECRET".into()),
        ..Default::default()
    };
    assert!(!format!("{source:?}").contains("PRIVATE_DEBUG_SECRET"));
}

#[tokio::test]
async fn review_scope_survives_reload_and_changes_without_a_new_token() {
    let dir = tempfile::tempdir().unwrap();
    let credentials = Arc::new(common::MemoryCredentials::default());
    {
        let store = Store::open_with_credentials(dir.path(), credentials.clone()).unwrap();
        let mut settings = Settings::default();
        settings.source_connectors.push(SourceConnector {
            id: "work".into(),
            label: "Work".into(),
            account: "alice".into(),
            owners: vec!["acme".into()],
            reviewers: vec!["alice".into()],
            token: Some("fixture-secret".into()),
            ..Default::default()
        });
        store.save_settings(&settings).unwrap();
    }
    for value in [true, false, true] {
        {
            let store = Store::open_with_credentials(dir.path(), credentials.clone()).unwrap();
            let mut public = store.public_settings().unwrap();
            assert!(public.source_connectors[0].token.is_none());
            assert!(public.source_connectors[0].has_token);
            public.source_connectors[0].review_all_open_pull_requests = value;
            store.save_settings(&public).unwrap();
        }
        let reopened = Store::open_with_credentials(dir.path(), credentials.clone()).unwrap();
        let public = reopened.public_settings().unwrap();
        assert_eq!(
            public.source_connectors[0].review_all_open_pull_requests,
            value
        );
        assert!(public.source_connectors[0].token.is_none());
        assert_eq!(
            reopened.token_for_source("work").await.unwrap(),
            "fixture-secret"
        );
    }
}

#[tokio::test]
async fn pull_request_authors_save_normalizes_and_reopens_per_source() {
    let dir = tempfile::tempdir().unwrap();
    let f = common::open_with_api(dir.path().into(), "http://127.0.0.1:9").unwrap();
    let mut settings = f.settings().unwrap();
    settings.source_connectors = serde_json::from_value(serde_json::json!([
        {"id":"a","label":"A","type":"github_issues","account":"alice",
         "owners":["acme"],"authors":["alice"],"reviewers":["alice"],
         "token":"fixture-a","review_all_open_pull_requests":true,
         "pull_request_authors":[" CCarneroMerida ","", "  ","ccarneromerida","NEXT-dvalverde"," laubernal "]},
        {"id":"b","label":"B","type":"github_issues","account":"alice",
         "owners":["acme"],"authors":["alice"],"reviewers":["alice"],
         "token":"fixture-b","pull_request_authors":["Other"]}
    ])).unwrap();
    let saved = f.save_settings(settings).unwrap();
    assert_eq!(
        saved.source_connectors[0].pull_request_authors,
        ["ccarneromerida", "next-dvalverde", "laubernal"]
    );
    assert_eq!(saved.source_connectors[1].pull_request_authors, ["other"]);
    assert_eq!(saved.source_connectors[0].authors, ["alice"]);
    assert_eq!(saved.source_connectors[0].reviewers, ["alice"]);
    let mut next = saved;
    next.source_connectors[0].review_all_open_pull_requests = false;
    f.save_settings(next).unwrap();
    f.shutdown().await;
    drop(f);
    let reopened = common::open_with_api(dir.path().into(), "http://127.0.0.1:9").unwrap();
    let mut restored = reopened.settings().unwrap();
    assert!(!restored.source_connectors[0].review_all_open_pull_requests);
    assert_eq!(
        restored.source_connectors[0].pull_request_authors,
        ["ccarneromerida", "next-dvalverde", "laubernal"]
    );
    assert_eq!(
        restored.source_connectors[1].pull_request_authors,
        ["other"]
    );
    assert!(restored
        .source_connectors
        .iter()
        .all(|s| s.token.is_none() && s.has_token));
    let b = serde_json::to_value(&restored.source_connectors[1]).unwrap();
    restored.source_connectors[0].pull_request_authors.clear();
    let cleared = reopened.save_settings(restored).unwrap();
    assert!(cleared.source_connectors[0].pull_request_authors.is_empty());
    assert_eq!(
        serde_json::to_value(&cleared.source_connectors[1]).unwrap(),
        b
    );
    reopened.shutdown().await;
    drop(reopened);
    let store = Store::open_with_credentials(dir.path(), common::backend(dir.path())).unwrap();
    assert_eq!(store.token_for_source("a").await.unwrap(), "fixture-a");
    assert_eq!(store.token_for_source("b").await.unwrap(), "fixture-b");
    assert!(store.public_settings().unwrap().source_connectors[0]
        .pull_request_authors
        .is_empty());
}

#[tokio::test]
async fn azure_credential_binding_is_provider_and_organization_specific() {
    let dir = tempfile::tempdir().unwrap();
    let credentials = Arc::new(common::MemoryCredentials::default());
    let store = Store::open_with_credentials(dir.path(), credentials).unwrap();
    let mut settings: Settings = serde_json::from_value(serde_json::json!({
        "source_connectors": [{
            "id": "azure", "label": "Azure", "type": "azure_devops",
            "account": "33333333-3333-4333-8333-333333333333",
            "token": "fake-azure-pat",
            "azure_devops": {
                "organization": "contoso",
                "repositories": [{
                    "project_id": "11111111-1111-4111-8111-111111111111",
                    "repository_id": "22222222-2222-4222-8222-222222222222"
                }]
            }
        }]
    }))
    .unwrap();
    store.save_settings(&settings).unwrap();
    settings = store.public_settings().unwrap();
    assert!(!serde_json::to_string(&settings)
        .unwrap()
        .contains("fake-azure-pat"));
    assert!(store.token_for_github_source("azure").await.is_err());
    let valid = serde_json::to_value(&settings).unwrap();
    let mut invalid = settings.clone();
    invalid.source_connectors[0]
        .azure_devops
        .as_mut()
        .unwrap()
        .repositories[0]
        .repository_id = "00000000-0000-0000-0000-000000000000".into();
    assert!(store.save_settings(&invalid).is_err());
    let mut invalid = settings.clone();
    let config = invalid.source_connectors[0].azure_devops.as_mut().unwrap();
    let mut other = config.repositories[0].clone();
    other.repository_id = "44444444-4444-4444-8444-444444444444".into();
    config.boards.push(other.clone());
    assert!(store.save_settings(&invalid).is_err());
    let config = invalid.source_connectors[0].azure_devops.as_mut().unwrap();
    config.repositories.push(other);
    config.boards = config.repositories.clone();
    assert!(store.save_settings(&invalid).is_err());
    assert_eq!(
        serde_json::to_value(store.public_settings().unwrap()).unwrap(),
        valid
    );

    let mut changed_actor = settings.clone();
    changed_actor.source_connectors[0].account = "44444444-4444-4444-8444-444444444444".into();
    assert!(store.save_settings(&changed_actor).is_err());
    let mut changed_provider = settings.clone();
    changed_provider.source_connectors[0].kind = factory_core::SourceKind::GithubIssues;
    changed_provider.source_connectors[0].account = "alice".into();
    changed_provider.source_connectors[0].azure_devops = None;
    assert!(store.save_settings(&changed_provider).is_err());
    settings.source_connectors[0]
        .azure_devops
        .as_mut()
        .unwrap()
        .organization = "other".into();
    assert!(store.save_settings(&settings).is_err());
    assert_eq!(
        store.token_for_source("azure").await.unwrap(),
        "fake-azure-pat"
    );
}
