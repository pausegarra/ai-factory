use super::*;
use anyhow::{Context as _, ensure};
use factory_core::{AzureDevOpsConfig, AzureRepositoryScope, azure_organization, azure_uuid};
use std::collections::{BTreeMap, HashSet};

const AZURE: &str = "azure_devops";
const NONE: &str = "None (PR reviews only)";

fn canonical_scopes(values: &Value) -> Vec<AzureRepositoryScope> {
    let mut seen = HashSet::new();
    values
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| AzureRepositoryScope {
            project_id: value_text(&v["project_id"]).trim().to_ascii_lowercase(),
            repository_id: value_text(&v["repository_id"]).trim().to_ascii_lowercase(),
        })
        .filter(|pair| seen.insert(pair.clone()))
        .collect()
}

pub(super) fn normalize(source: &mut Value) -> anyhow::Result<()> {
    let config = &source[AZURE];
    let organization = azure_organization(&value_text(&config["organization"]))
        .context("Enter a valid Azure DevOps organization.")?;
    azure_uuid(&value_text(&source["account"])).context("Enter a valid Azure DevOps user ID.")?;
    let repositories = canonical_scopes(&config["repositories"]);
    ensure!(
        !repositories.is_empty()
            && repositories
                .iter()
                .all(|scope| azure_uuid(&scope.project_id).is_ok()
                    && azure_uuid(&scope.repository_id).is_ok()),
        "Enter valid Azure project and repository IDs."
    );
    let boards = canonical_scopes(&config["boards"]);
    let mut projects = HashSet::new();
    ensure!(
        boards
            .iter()
            .all(|scope| repositories.contains(scope) && projects.insert(&scope.project_id)),
        "Choose one configured Boards repository per project."
    );
    source[AZURE] = json!(AzureDevOpsConfig {
        organization,
        repositories,
        boards
    });
    Ok(())
}

fn prune_boards(config: &mut Value) {
    let scopes = canonical_scopes(&config["repositories"]);
    let mut boards = canonical_scopes(&config["boards"]);
    boards.retain(|pair| scopes.contains(pair));
    config["boards"] = json!(boards);
}

fn choose_board(config: &mut Value, project: &str, repository: &str) {
    let mut boards = canonical_scopes(&config["boards"]);
    boards.retain(|pair| pair.project_id != project);
    if let Some(pair) = canonical_scopes(&config["repositories"])
        .into_iter()
        .find(|pair| {
            pair.project_id == project && pair.repository_id == repository && !repository.is_empty()
        })
    {
        boards.push(pair);
    }
    config["boards"] = json!(boards);
}

impl Desktop {
    fn scope_input(
        &mut self,
        index: usize,
        key: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let editor = self.preferences.editor.as_ref().unwrap();
        let value = value_text(&editor.draft[AZURE]["repositories"][index][key]);
        let input = self.input(
            format!("azure-{index}-{key}"),
            value,
            "",
            false,
            false,
            window,
            cx,
            move |this, v, cx| {
                if let Some(editor) = this.preferences.editor.as_mut() {
                    let config = &mut editor.draft[AZURE];
                    if let Some(pair) = config["repositories"].get_mut(index) {
                        pair[key] = json!(v);
                        prune_boards(config);
                        editor.board_project = None;
                        editor.error.clear();
                        cx.notify();
                    }
                }
            },
        );
        field(
            if key == "project_id" {
                "Project ID"
            } else {
                "Repository ID"
            },
            input,
            "",
        )
    }

    fn repository_row(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> Div {
        col()
            .gap(px(12.))
            .child(
                row()
                    .items_start()
                    .gap(px(16.))
                    .child(self.scope_input(index, "project_id", window, cx))
                    .child(self.scope_input(index, "repository_id", window, cx)),
            )
            .child(row().child(button(
                format!("remove-repository-{index}"),
                "Remove repository",
                false,
                cx,
                move |this, _, cx| {
                    let Some(editor) = this.preferences.editor.as_mut() else {
                        return;
                    };
                    let config = &mut editor.draft[AZURE];
                    if let Some(repos) = config["repositories"].as_array_mut()
                        && index < repos.len()
                    {
                        repos.remove(index);
                        prune_boards(config);
                        editor.board_project = None;
                        editor.error.clear();
                        // Row IDs use their current index. Rebuild bindings after a removal.
                        this.inputs.retain(|id, _| !id.starts_with("azure-"));
                        cx.notify();
                    }
                },
            )))
    }

    fn board_selector(
        &self,
        project: String,
        options: Vec<String>,
        selected: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Div {
        let editor = self.preferences.editor.as_ref().unwrap();
        let open = editor.board_project.as_ref() == Some(&project);
        let id = project.clone();
        let mut menu = col()
            .rounded(px(6.))
            .border_1()
            .border_color(rgb(0x3a3a38))
            .bg(rgb(0x272727))
            .child(
                row()
                    .id(SharedString::from(format!("board-{project}")))
                    .tab_index(0)
                    .cursor_pointer()
                    .px(px(12.))
                    .h(px(40.))
                    .justify_between()
                    .focus_visible(|d| d.bg(rgb(0x393937)))
                    .child(label(selected.unwrap_or(NONE).to_owned()))
                    .child(icon("caret-down", 14., 0xc9c9c7))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(editor) = this.preferences.editor.as_mut() {
                            editor.board_project = (!open).then(|| id.clone());
                            cx.notify();
                        }
                    })),
            );
        if open {
            for repo in std::iter::once(String::new()).chain(options) {
                let id = project.clone();
                let text = if repo.is_empty() {
                    NONE.to_owned()
                } else {
                    repo.clone()
                };
                menu = menu.child(
                    row()
                        .id(SharedString::from(format!("target-{id}-{repo}")))
                        .tab_index(0)
                        .cursor_pointer()
                        .px(px(12.))
                        .py(px(8.))
                        .hover(|d| d.bg(rgb(0x393937)))
                        .focus_visible(|d| d.bg(rgb(0x393937)))
                        .child(label(text))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(editor) = this.preferences.editor.as_mut() {
                                choose_board(&mut editor.draft[AZURE], &id, &repo);
                                editor.board_project = None;
                                editor.error.clear();
                                cx.notify();
                            }
                        })),
                );
            }
        }
        col()
            .gap(px(8.))
            .child(caption("Boards target repository"))
            .child(menu)
            .child(note(project))
    }

    pub(super) fn azure_form(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let editor = self.preferences.editor.as_ref().unwrap();
        let configured = has_credential(&editor.original, &editor.draft);
        let config = &editor.draft[AZURE];
        let count = config["repositories"].as_array().map_or(0, Vec::len);
        let boards = canonical_scopes(&config["boards"]);
        let mut projects: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for pair in canonical_scopes(&config["repositories"]) {
            if azure_uuid(&pair.project_id).is_ok() {
                let group = projects.entry(pair.project_id).or_default();
                if azure_uuid(&pair.repository_id).is_ok() {
                    group.push(pair.repository_id);
                }
            }
        }
        let mut body = col()
            .gap(px(16.))
            .child(
                row()
                    .gap(px(16.))
                    .items_start()
                    .child(self.connector_field("organization", "Organization", "", window, cx))
                    .child(self.connector_field(
                        "token",
                        "PAT",
                        "Leave blank to keep a configured token.",
                        window,
                        cx,
                    )),
            )
            .child(
                row()
                    .items_start()
                    .gap(px(16.))
                    .child(self.connector_field("account", "User ID", "", window, cx))
                    .child(div().flex_1().pt(px(28.)).child(note(if configured {
                        "Token configured"
                    } else {
                        "Token not configured"
                    }))),
            );
        for i in 0..count {
            body = body.child(self.repository_row(i, window, cx));
        }
        body = body.child(row().child(button(
            "add-repository",
            "Add repository",
            false,
            cx,
            |this, _, cx| {
                if let Some(editor) = this.preferences.editor.as_mut()
                    && let Some(repos) = editor.draft[AZURE]["repositories"].as_array_mut()
                {
                    repos.push(json!({"project_id":"","repository_id":""}));
                    editor.board_project = None;
                    editor.error.clear();
                    cx.notify();
                }
            },
        )));
        for (project, options) in projects {
            let target = boards
                .iter()
                .find(|scope| scope.project_id == project)
                .map(|scope| scope.repository_id.as_str());
            body = body.child(self.board_selector(project, options, target, cx));
        }
        if !boards.is_empty() {
            body = body.child(row().child(self.connector_field(
                "issue_title_prefix",
                "New issue title prefix",
                "",
                window,
                cx,
            )));
        }
        body
    }
}

#[cfg(any(
    test,
    all(feature = "visual-tests", debug_assertions, target_os = "macos")
))]
pub(super) fn example() -> Value {
    let mut item = connector(AZURE);
    item["account"] = json!("33333333-3333-4333-8333-333333333333");
    let pair = json!({"project_id":"aaaaaaaa-1111-4111-8111-111111111111","repository_id":"bbbbbbbb-2222-4222-8222-222222222222"});
    item[AZURE] = json!({"organization":"contoso","repositories":[pair],"boards":[pair]});
    item
}

#[cfg(test)]
mod tests {

    use super::*;

    #[::core::prelude::v1::test]
    fn new_source_starts_empty_and_requires_valid_ids_and_token() {
        let mut item = connector(AZURE);
        assert!(item[AZURE]["repositories"].as_array().unwrap().is_empty());
        assert_eq!(item["label"], "Azure DevOps");
        item["account"] = example()["account"].clone();
        item[AZURE]["organization"] = json!("contoso");
        let mut editor = edit(item);
        assert!(normalized(&editor, &[]).is_err());
        editor.draft[AZURE] = example()[AZURE].clone();
        assert_eq!(
            normalized(&editor, &[]).unwrap_err().to_string(),
            "Source connector token is required."
        );
        editor.draft["token"] = json!(" replacement ");
        editor.draft[AZURE]["organization"] = json!(" Contoso ");
        let result = normalized(&editor, &[]).unwrap();
        assert_eq!(result[AZURE]["organization"], "contoso");
        assert_eq!(result["token"], "replacement");
        assert_eq!(result["issue_title_prefix"], "[AI]");
        assert_eq!(result[AZURE]["boards"], result[AZURE]["repositories"]);
        editor.draft["owners"] = json!(["team"]);
        assert!(normalized(&editor, &[]).is_err());
    }

    #[::core::prelude::v1::test]
    fn stored_credential_is_bound_to_source_provider_organization_and_user() {
        let mut stored = example();
        stored["has_token"] = json!(true);
        let mut editor = edit(stored.clone());
        editor.draft[AZURE]["organization"] = json!(" Contoso ");
        editor.draft["token"] = json!("  ");
        assert!(normalized(&editor, &[]).unwrap().get("token").is_none());
        for (field, value) in [
            ("id", "another"),
            ("account", "12345678-1234-4234-8234-123456789012"),
            ("type", "github_issues"),
        ] {
            editor.draft = stored.clone();
            editor.draft[field] = json!(value);
            assert!(!has_credential(&stored, &editor.draft));
            assert!(normalized(&editor, &[]).is_err());
        }
        editor.draft = stored;
        editor.draft[AZURE]["organization"] = json!("northwind");
        assert!(normalized(&editor, &[]).is_err());
        editor.draft["token"] = json!("new-fixture");
        let updated = normalized(&editor, &[]).unwrap();
        assert_eq!(updated["has_token"], false);
        assert_eq!(updated["token"], "new-fixture");
    }

    #[::core::prelude::v1::test]
    fn equivalent_uuids_preserve_boards_and_duplicates_collapse() {
        let mut source = example();
        source["has_token"] = json!(true);
        let mut editor = edit(source.clone());
        let config = &mut editor.draft[AZURE];
        let mut duplicate = config["repositories"][0].clone();
        for field in ["project_id", "repository_id"] {
            duplicate[field] = json!(format!(
                " {} ",
                value_text(&duplicate[field]).to_uppercase()
            ));
        }
        config["repositories"] = json!([duplicate, duplicate]);
        prune_boards(config);
        assert_eq!(normalized(&editor, &[]).unwrap(), source);
        editor.draft[AZURE]["repositories"] = json!([]);
        prune_boards(&mut editor.draft[AZURE]);
        assert_eq!(editor.draft[AZURE]["boards"], json!([]));
    }

    #[::core::prelude::v1::test]
    fn board_targets_require_valid_repo_in_scope_and_one_target_per_project() {
        let mut source = example();
        source["has_token"] = json!(true);
        let pair = source[AZURE]["repositories"][0].clone();
        let other_id = "44444444-4444-4444-8444-444444444444";
        let other = json!({"project_id":pair["project_id"],"repository_id":other_id});
        let mut editor = edit(source);
        editor.draft[AZURE]["boards"] = json!([other]);
        assert!(normalized(&editor, &[]).is_err());
        editor.draft[AZURE]["repositories"] = json!([pair, other]);
        editor.draft[AZURE]["boards"] = json!([pair, other]);
        assert!(normalized(&editor, &[]).is_err());
        let project = value_text(&pair["project_id"]);
        choose_board(&mut editor.draft[AZURE], &project, other_id);
        let result = normalized(&editor, &[]).unwrap();
        assert_eq!(result[AZURE]["boards"], json!([other]));
        choose_board(&mut editor.draft[AZURE], &project, "");
        let result = normalized(&editor, &[]).unwrap();
        let parsed: SourceConnector = serde_json::from_value(result).unwrap();
        assert!(parsed.supports_trigger("pr_review"));
        assert!(!parsed.supports_trigger("new_issue"));
        assert!(!parsed.supports_trigger("release"));
        for field in ["project_id", "repository_id"] {
            for id in ["invalid", "00000000-0000-0000-0000-000000000000"] {
                editor.draft[AZURE]["repositories"] = json!([pair]);
                editor.draft[AZURE]["repositories"][0][field] = json!(id);
                assert_eq!(
                    normalized(&editor, &[]).unwrap_err().to_string(),
                    "Enter valid Azure project and repository IDs."
                );
            }
        }
    }

    #[::core::prelude::v1::test]
    fn both_destinations_include_azure_sources_and_use_provider_neutral_feedback() {
        let source = example();
        let github = connector("github_issues");
        assert!(!github_only(&[]));
        assert!(github_only(std::slice::from_ref(&github)));
        assert!(!github_only(&[source.clone(), github]));
        for kind in ["telegram", "google_chat"] {
            let mut item = connector(kind);
            item["enabled"] = json!(true);
            if kind == "telegram" {
                item["config"]["chat_id"] = json!("42");
                item["config"]["has_token"] = json!(true);
            } else {
                item["config"]["has_webhook_url"] = json!(true);
            }
            item["config"]["token_profile_ids"] = json!([source["id"]]);
            let editor = edit(item);
            let result = normalized(&editor, std::slice::from_ref(&source)).unwrap();
            assert_eq!(result["config"]["token_profile_ids"], json!([source["id"]]));
            assert_eq!(
                normalized(&editor, &[]).unwrap_err().to_string(),
                "Select available source connectors."
            );
        }
    }
}
