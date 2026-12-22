use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AzureRepositoryScope {
    pub project_id: String,
    pub repository_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AzureDevOpsConfig {
    pub organization: String,
    pub repositories: Vec<AzureRepositoryScope>,
    #[serde(default)]
    pub boards: Vec<AzureRepositoryScope>,
}

pub fn azure_organization(value: &str) -> Result<String> {
    let value = value.trim().to_ascii_lowercase();
    let bytes = value.as_bytes();
    ensure!(
        (1..=50).contains(&bytes.len())
            && bytes.first().is_some_and(u8::is_ascii_alphanumeric)
            && bytes.last().is_some_and(u8::is_ascii_alphanumeric)
            && bytes
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || *b == b'-'),
        "Invalid Azure DevOps organization"
    );
    Ok(value)
}

pub fn azure_uuid(value: &str) -> Result<String> {
    let value = value.trim();
    let id =
        uuid::Uuid::parse_str(value).map_err(|_| anyhow::anyhow!("Invalid Azure DevOps UUID"))?;
    ensure!(
        !id.is_nil() && id.to_string().eq_ignore_ascii_case(value),
        "Invalid Azure DevOps UUID"
    );
    Ok(id.to_string())
}

impl AzureDevOpsConfig {
    pub(crate) fn normalize(&mut self) -> Result<()> {
        self.organization = azure_organization(&self.organization)?;
        for scopes in [&mut self.repositories, &mut self.boards] {
            for scope in scopes.iter_mut() {
                scope.project_id = azure_uuid(&scope.project_id)?;
                scope.repository_id = azure_uuid(&scope.repository_id)?;
            }
            let mut seen = HashSet::new();
            scopes.retain(|scope| seen.insert(scope.clone()));
        }
        ensure!(
            !self.repositories.is_empty(),
            "Azure DevOps requires at least one repository"
        );
        let mut projects = HashSet::new();
        for scope in &self.boards {
            ensure!(
                self.repositories.contains(scope),
                "Azure Boards target is outside repository scope"
            );
            ensure!(
                projects.insert(&scope.project_id),
                "Azure Boards requires one target per project"
            );
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AzureRateKey {
    pub organization: String,
    pub actor_id: String,
}

impl AzureRateKey {
    pub fn new(organization: &str, actor_id: &str) -> Result<Self> {
        Ok(Self {
            organization: azure_organization(organization)?,
            actor_id: azure_uuid(actor_id)?,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AzureSourceIdentity {
    pub organization: String,
    pub project_id: String,
    pub repository_id: String,
    pub project_name: String,
    pub repository_name: String,
    pub actor_id: String,
}

impl AzureSourceIdentity {
    pub fn repository_key(&self) -> String {
        format!(
            "azure.devops.{}/{}.{}",
            self.organization, self.project_id, self.repository_id
        )
        .to_ascii_lowercase()
    }

    pub fn review_event_id(&self, number: u64, head_sha: &str) -> String {
        format!(
            "azure-review:{}#{number}:{}:{}",
            self.repository_key(),
            self.actor_id.to_ascii_lowercase(),
            head_sha.to_ascii_lowercase()
        )
    }

    pub fn work_item_event_id(&self, number: u64) -> String {
        format!(
            "azure-work-item:{}#{number}",
            self.organization.to_ascii_lowercase()
        )
    }

    pub fn scope(&self) -> AzureRepositoryScope {
        AzureRepositoryScope {
            project_id: self.project_id.clone(),
            repository_id: self.repository_id.clone(),
        }
    }

    pub fn web_url(&self, number: u64, trigger: &str) -> Result<String> {
        for name in [&self.project_name, &self.repository_name] {
            ensure!(
                !name.trim().is_empty()
                    && name != "."
                    && name != ".."
                    && !name.chars().any(char::is_control),
                "Invalid Azure DevOps resource name"
            );
        }
        let mut url = reqwest::Url::parse("https://dev.azure.com/")?;
        {
            let mut path = url
                .path_segments_mut()
                .map_err(|_| anyhow::anyhow!("Invalid Azure URL"))?;
            path.pop_if_empty()
                .push(&self.organization)
                .push(&self.project_name);
            match trigger {
                "pr_review" => {
                    path.push("_git")
                        .push(&self.repository_name)
                        .push("pullrequest");
                }
                "new_issue" => {
                    path.push("_workitems").push("edit");
                }
                _ => anyhow::bail!("Unsupported Azure trigger"),
            }
            path.push(&number.to_string());
        }
        Ok(url.into())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AzureScanStamp {
    pub source_id: String,
    pub scope: AzureRepositoryScope,
    pub trigger: String,
    pub binding: String,
    pub signature: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AzureReviewSnapshot {
    pub head_sha: String,
    pub base_sha: String,
    pub source_repository: String,
    pub source_ref: String,
    pub target_repository: String,
    pub target_ref: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AzureIssueWorkspace {
    pub repository: String,
    pub base_ref: String,
    pub base_sha: String,
    pub branch: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AzurePublishedPr {
    pub number: u64,
    pub url: String,
    pub head_sha: String,
    pub linked: bool,
}
