use super::*;
use anyhow::{Context as _, ensure};
use url::Url;

pub(super) fn repository(org: &str, project: &str, repo: &str) -> String {
    format!("{org}/{project}/{repo}")
}

pub(super) fn resource_name(trigger: &str) -> &'static str {
    if trigger == "new_issue" {
        "Work Item"
    } else {
        "PR"
    }
}

#[derive(Clone, Copy)]
pub(super) enum Resource {
    Original,
    PublishedPr,
}

impl Resource {
    pub(super) fn url(self, detail: &RunDetail) -> anyhow::Result<String> {
        if matches!(self, Self::Original) {
            return Ok(detail.run.azure_resource_url()?.to_owned());
        }

        // A published PR can outlive a project or repository rename. Verify the
        // persisted organization and PR number without assuming today's names.
        let pr = detail
            .azure_published_pr
            .as_ref()
            .context("No published Azure PR")?;
        let identity = detail
            .event
            .azure_devops
            .as_ref()
            .context("Missing Azure identity")?;
        let url = Url::parse(&pr.url).context("Invalid published Azure PR URL")?;
        let number = pr.number.to_string();
        let valid_path = url.path_segments().is_some_and(|segments| {
            let parts = segments.collect::<Vec<_>>();
            matches!(
                parts.as_slice(),
                [org, project, "_git", repo, "pullrequest", id]
                    if *org == identity.organization
                        && !project.is_empty()
                        && !repo.is_empty()
                        && *id == number
            )
        });
        ensure!(
            url.scheme() == "https"
                && url.host_str() == Some("dev.azure.com")
                && url.port().is_none()
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
                && valid_path
                && (1..=i32::MAX as u64).contains(&pr.number),
            "Invalid published Azure PR URL"
        );
        Ok(url.into())
    }

    pub(super) fn open_with(
        self,
        detail: &RunDetail,
        open: impl FnOnce(String) -> std::io::Result<()>,
    ) -> anyhow::Result<()> {
        open(self.url(detail)?)
            .map_err(|_| anyhow::anyhow!("Cannot open the Azure resource in your browser"))
    }

    pub(super) fn link(self, text: String, cx: &mut Context<Desktop>) -> Stateful<Div> {
        let id = match self {
            Self::Original => "open-azure-resource",
            Self::PublishedPr => "open-azure-published-pr",
        };
        link(id, text, cx, move |this, cx| {
            let Some(session) = &this.history.detail else {
                return;
            };
            let ticket = this.history.serial;
            let run_id = session.id.clone();
            let factory = this.factory.clone();
            this.task(
                cx,
                async move {
                    tokio::task::spawn_blocking(move || {
                        let detail = factory.run_detail(&run_id)?;
                        self.open_with(&detail, open::that)
                    })
                    .await?
                },
                move |this, result, _| {
                    if ticket == this.history.serial
                        && let Err(error) = result
                    {
                        this.notice = format!("Could not open the Azure resource. {error}");
                    }
                },
            );
        })
        .child(icon("arrow-up-right", 14., 0xaeaeac))
    }
}
