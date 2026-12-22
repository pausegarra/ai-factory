use super::{review, AzureReadRequest};
use crate::{
    AzureRepositoryScope, AzureSourceIdentity, Factory, Result, SourceConnector, TriggerEvent,
};
use anyhow::{ensure, Context};
use serde_json::{json, Value};

pub fn candidate(
    source: &SourceConnector,
    scope: &AzureRepositoryScope,
    repository: &Value,
    item: &Value,
    states: &Value,
) -> Result<Option<TriggerEvent>> {
    review::parse_repository(repository, scope)?;
    let fields = &item["fields"];
    let config = source
        .azure_devops
        .as_ref()
        .context("Missing Azure configuration")?;
    ensure!(
        config.boards.contains(scope),
        "Azure Boards target is not authorized"
    );
    let project = repository["project"]["name"]
        .as_str()
        .context("Missing Azure project name")?;
    ensure!(
        fields["System.TeamProject"].as_str() == Some(project),
        "Azure Work Item project mismatch"
    );
    let creator = fields["System.CreatedBy"]["id"]
        .as_str()
        .context("Missing Work Item creator")?;
    let title = fields["System.Title"]
        .as_str()
        .context("Missing Work Item title")?;
    if !creator.eq_ignore_ascii_case(&source.account)
        || !source.matches_issue_title(title, "new_issue")
    {
        return Ok(None);
    }
    let state = fields["System.State"]
        .as_str()
        .context("Missing Work Item state")?;
    let category = super::collection_page(states)?
        .iter()
        .find(|row| row["name"].as_str() == Some(state))
        .and_then(|row| row["category"].as_str())
        .context("Unknown Work Item state category")?;
    match category {
        "Proposed" | "InProgress" => {}
        "Completed" | "Removed" | "Resolved" => return Ok(None),
        _ => anyhow::bail!("Unknown Work Item state category"),
    }
    let number = item["id"]
        .as_u64()
        .filter(|id| *id > 0 && *id <= i32::MAX as u64)
        .context("Invalid Work Item ID")?;
    let rev = item["rev"]
        .as_u64()
        .filter(|rev| *rev > 0)
        .context("Invalid Work Item revision")?;
    let kind = fields["System.WorkItemType"]
        .as_str()
        .context("Missing Work Item type")?;
    let description = fields["System.Description"].as_str().unwrap_or_default();
    let identity = AzureSourceIdentity {
        organization: config.organization.clone(),
        project_id: scope.project_id.clone(),
        repository_id: scope.repository_id.clone(),
        project_name: project.into(),
        repository_name: repository["name"]
            .as_str()
            .context("Missing Azure repo name")?
            .into(),
        actor_id: source.account.clone(),
    };
    Ok(Some(TriggerEvent {
        event_id: identity.work_item_event_id(number),
        trigger_id: "new_issue".into(),
        repository: identity.repository_key(),
        number,
        title: title.into(),
        body: description.into(),
        actor: source.account.clone(),
        origin_token_profile_id: Some(source.id.clone()),
        url: identity.web_url(number, "new_issue")?,
        head_sha: String::new(),
        payload: json!({"provider":"azure_devops","work_item":{"id":number,"rev":rev,"title":title,"description":description,"type":kind,"state":state,"category":category,"creator_id":source.account,"project_id":scope.project_id}}),
        azure_devops: Some(identity),
    }))
}

pub(crate) async fn current_with_client(
    factory: &Factory,
    event: &TriggerEvent,
    client: &super::AzureDevOps,
    require_eligible: bool,
) -> Result<(Value, Value)> {
    if require_eligible {
        client.validate_event_current(event)?;
    }
    let settings = factory.store.public_settings()?;
    let source = settings.source_for_event(event)?;
    let scope = event
        .azure_devops
        .as_ref()
        .context("Missing Azure identity")?
        .scope();
    client.read(&AzureReadRequest::Actor).await?;
    let repository = client
        .read(&AzureReadRequest::Repository(scope.clone()))
        .await?
        .body;
    let item = client
        .read(&AzureReadRequest::WorkItem(scope.clone(), event.number))
        .await?
        .body;
    ensure!(
        item["id"].as_u64() == Some(event.number),
        "Azure Work Item ID mismatch"
    );
    review::parse_repository(&repository, &scope)?;
    ensure!(
        item["fields"]["System.TeamProject"] == repository["project"]["name"]
            && item["fields"]["System.CreatedBy"]["id"]
                .as_str()
                .is_some_and(|id| id.eq_ignore_ascii_case(&event.actor)),
        "Azure Work Item provenance mismatch"
    );
    if require_eligible {
        let kind = item["fields"]["System.WorkItemType"]
            .as_str()
            .context("Missing Work Item type")?;
        let states = client
            .read(&AzureReadRequest::ItemStates(scope.clone(), kind.into()))
            .await?
            .body;
        ensure!(
            candidate(source, &scope, &repository, &item, &states)?.is_some(),
            "Azure Work Item no longer eligible"
        );
    }
    let latest = factory.store.public_settings()?;
    let latest_source = latest.source_for_event(event)?;
    if require_eligible {
        ensure!(
            latest_source.issue_title_prefix == source.issue_title_prefix,
            "Azure Work Item prefix changed"
        );
        client.validate_event_current(event)?;
    }
    Ok((repository, item))
}
