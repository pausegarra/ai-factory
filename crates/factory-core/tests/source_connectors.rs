use factory_core::*;
use serde_json::json;

#[test]
fn old_profiles_and_global_scopes_do_not_create_sources() {
    let raw = json!({
        "owners": ["legacy-org"], "authors": ["alice"], "reviewers": ["alice"],
        "token_profiles": [{"id":"old", "label":"Old", "account":"alice",
            "token":"old-fixture-secret", "has_token":true}],
        "codex_bindings": {}, "notification_connectors": []
    });
    let settings: Settings = serde_json::from_value(raw).unwrap();
    assert!(settings.source_connectors.is_empty());
    let encoded = serde_json::to_value(settings).unwrap();
    assert_eq!(encoded["source_connectors"], json!([]));
    for key in ["token_profiles", "owners", "authors", "reviewers"] {
        assert!(encoded.get(key).is_none(), "retained old field: {key}");
    }
}

fn source(id: &str) -> SourceConnector {
    SourceConnector {
        id: id.into(),
        label: id.into(),
        account: "alice".into(),
        ..Default::default()
    }
}
#[test]
fn sources_allow_shared_accounts_and_deny_invalid_metadata() {
    let s = Settings {
        source_connectors: vec![source("a"), source("b")],
        ..Default::default()
    };
    s.validate().unwrap();
    for patch in ["duplicate", "unsafe", "label", "account", "scope"] {
        let mut invalid = s.clone();
        match patch {
            "duplicate" => invalid.source_connectors[1].id = "a".into(),
            "unsafe" => invalid.source_connectors[1].id = "../b".into(),
            "label" => invalid.source_connectors[1].label = " ".into(),
            "account" => invalid.source_connectors[1].account = "".into(),
            _ => invalid.source_connectors[1].owners = vec!["team/repo".into()],
        }
        assert!(invalid.validate().is_err(), "{patch}");
    }
}
#[test]
fn new_sources_do_not_inherit_legacy_scopes_and_require_a_supported_type() {
    let raw = json!({"owners":["legacy"],"authors":["alice"],"reviewers":["alice"],
        "source_connectors":[{"id":"a","label":"Work","type":"github_issues","account":"alice"}]});
    let s: Settings = serde_json::from_value(raw.clone()).unwrap();
    assert!(s.source_connectors[0].owners.is_empty());
    assert!(!s.source_connectors[0].allows_actor("new_issue"));
    for field in ["owners", "authors", "reviewers"] {
        let mut invalid = raw.clone();
        invalid["source_connectors"][0][field] = serde_json::Value::Null;
        assert!(serde_json::from_value::<Settings>(invalid).is_err());
    }
    for kind in [None, Some("future")] {
        let mut invalid = raw.clone();
        if let Some(kind) = kind {
            invalid["source_connectors"][0]["type"] = json!(kind);
        } else {
            invalid["source_connectors"][0]
                .as_object_mut()
                .unwrap()
                .remove("type");
        }
        assert!(serde_json::from_value::<Settings>(invalid).is_err());
    }
}

#[test]
fn review_scope_json_defaults_false_and_round_trips_both_values() {
    let base = json!({
        "id": "work", "label": "Work", "type": "github_issues",
        "account": "alice", "owners": ["acme"], "reviewers": ["alice"]
    });
    for value in [None, Some(false), Some(true)] {
        let mut raw = base.clone();
        if let Some(value) = value {
            raw["review_all_open_pull_requests"] = json!(value);
        }
        let settings: Settings =
            serde_json::from_value(json!({"source_connectors": [raw]})).unwrap();
        settings.validate().unwrap();
        let encoded = serde_json::to_value(&settings).unwrap();
        assert_eq!(
            encoded["source_connectors"][0]["review_all_open_pull_requests"],
            json!(value.unwrap_or(false))
        );
        let decoded: Settings = serde_json::from_value(encoded).unwrap();
        assert_eq!(
            serde_json::to_value(decoded).unwrap()["source_connectors"][0]
                ["review_all_open_pull_requests"],
            json!(value.unwrap_or(false))
        );
    }
}

#[test]
fn review_scope_rejects_explicit_non_boolean_json() {
    for value in [json!(null), json!("true"), json!(1)] {
        let raw = json!({"source_connectors": [{
            "id": "work", "label": "Work", "type": "github_issues",
            "account": "alice", "review_all_open_pull_requests": value
        }]});
        assert!(serde_json::from_value::<Settings>(raw).is_err());
    }
}

#[test]
fn pull_request_authors_default_and_round_trip_independently() {
    let legacy = json!({"id":"a","label":"A","type":"github_issues",
        "account":"alice","authors":["alice"],"reviewers":["alice"]});
    let old: SourceConnector = serde_json::from_value(legacy.clone()).unwrap();
    assert_eq!(
        serde_json::to_value(old).unwrap()["pull_request_authors"],
        json!([])
    );
    let mut first = legacy;
    first["pull_request_authors"] = json!(["first", "second"]);
    let settings: Settings = serde_json::from_value(json!({
        "source_connectors":[first, serde_json::to_value(source("b")).unwrap()]
    }))
    .unwrap();
    settings.validate().unwrap();
    let encoded = serde_json::to_value(&settings).unwrap();
    assert_eq!(
        encoded["source_connectors"][0]["pull_request_authors"],
        json!(["first", "second"])
    );
    assert_eq!(
        encoded["source_connectors"][1]["pull_request_authors"],
        json!([])
    );
    assert_eq!(encoded["source_connectors"][0]["authors"], json!(["alice"]));
    let decoded: Settings = serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(serde_json::to_value(decoded).unwrap(), encoded);
}

#[test]
fn pull_request_authors_reject_invalid_shapes_and_logins() {
    for value in [json!(null), json!("first"), json!(1), json!({}), json!([1])] {
        let mut raw = serde_json::to_value(source("a")).unwrap();
        raw["pull_request_authors"] = value;
        assert!(serde_json::from_value::<SourceConnector>(raw).is_err());
    }
    for value in ["team/repo", "", "with space"] {
        let mut raw = serde_json::to_value(source("a")).unwrap();
        raw["pull_request_authors"] = json!([value]);
        let invalid: SourceConnector = serde_json::from_value(raw).unwrap();
        assert!(invalid.validate().is_err());
    }
}

#[test]
fn pull_request_authors_predicate_respects_mode_empty_and_login() {
    let mut s = source("a");
    s.review_all_open_pull_requests = true;
    assert!(s.allows_pull_request_author(None));
    assert!(s.allows_pull_request_author(Some("outside")));
    s.pull_request_authors = vec!["first".into(), "SECOND".into(), "build[bot]".into()];
    for login in ["First", "second", "BUILD[bot]"] {
        assert!(s.allows_pull_request_author(Some(login)));
    }
    for login in [
        None,
        Some(""),
        Some("outside"),
        Some("with space"),
        Some("x/y"),
    ] {
        assert!(!s.allows_pull_request_author(login));
    }
    s.review_all_open_pull_requests = false;
    assert!(s.allows_pull_request_author(Some("outside")));
    assert!(s.allows_pull_request_author(None));
    assert_eq!(s.pull_request_authors, ["first", "SECOND", "build[bot]"]);
}

fn azure_source_json() -> serde_json::Value {
    json!({
        "id": "azure", "label": "Azure", "type": "azure_devops",
        "account": "33333333-3333-4333-8333-333333333333",
        "azure_devops": {
            "organization": " Contoso ",
            "repositories": [{
                "project_id": "11111111-1111-4111-8111-111111111111",
                "repository_id": "22222222-2222-4222-8222-222222222222"
            }]
        }
    })
}

#[test]
fn azure_source_validates_and_round_trips() {
    let settings: Settings = serde_json::from_value(json!({
        "source_connectors": [azure_source_json()]
    }))
    .unwrap();
    let encoded = serde_json::to_value(&settings).unwrap();
    assert_eq!(encoded["source_connectors"][0]["type"], "azure_devops");
    assert_eq!(
        encoded["source_connectors"][0]["azure_devops"]["organization"],
        "contoso"
    );
    let restored: Settings = serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(serde_json::to_value(restored).unwrap(), encoded);
}

#[test]
fn azure_source_rejects_bad_scope() {
    for org in ["", "../contoso", "https://contoso", "a b", "-abc", "abc-"] {
        let mut raw = azure_source_json();
        raw["azure_devops"]["organization"] = json!(org);
        assert!(serde_json::from_value::<Settings>(json!({"source_connectors":[raw]})).is_err());
    }
    let mut raw = azure_source_json();
    raw["azure_devops"]["repositories"] = json!([]);
    assert!(serde_json::from_value::<Settings>(json!({"source_connectors":[raw]})).is_err());
}

#[test]
fn azure_source_rejects_invalid_uuid_and_ambiguous_boards_mapping() {
    let source = azure_source_json();
    let rejects = |raw| {
        assert!(serde_json::from_value::<Settings>(json!({"source_connectors":[raw]})).is_err())
    };
    for id in ["invalid", "00000000-0000-0000-0000-000000000000"] {
        let mut raw = source.clone();
        raw["azure_devops"]["repositories"][0]["repository_id"] = json!(id);
        rejects(raw);
    }
    let mut raw = source.clone();
    let other = json!({"project_id":"11111111-1111-4111-8111-111111111111","repository_id":"44444444-4444-4444-8444-444444444444"});
    raw["azure_devops"]["boards"] = json!([other]);
    rejects(raw.clone());
    raw["azure_devops"]["repositories"]
        .as_array_mut()
        .unwrap()
        .push(other);
    raw["azure_devops"]["boards"] = raw["azure_devops"]["repositories"].clone();
    rejects(raw);
    assert!(serde_json::from_value::<Settings>(json!({"source_connectors":[source]})).is_ok());
}

#[test]
fn azure_source_capabilities_require_boards_mapping() {
    let settings: Settings = serde_json::from_value(json!({
        "source_connectors": [azure_source_json()]
    }))
    .unwrap();
    let source = &settings.source_connectors[0];
    assert!(source.allows_actor("pr_review"));
    for trigger in ["new_issue", "release", "pr_approved"] {
        assert!(!source.allows_actor(trigger));
    }
    let mut raw = azure_source_json();
    raw["azure_devops"]["boards"] = raw["azure_devops"]["repositories"].clone();
    let settings: Settings = serde_json::from_value(json!({"source_connectors":[raw]})).unwrap();
    assert!(settings.source_connectors[0].allows_actor("new_issue"));
}
