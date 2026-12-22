use super::*;
mod azure;
use factory_core::context::factory::domain::entities::{
    notification_connector::{NotificationConnector, validate_connectors},
    source_connector::SourceConnector,
};

const SOURCE: &str = "source_connectors";
const NOTIFICATIONS: &str = "notification_connectors";
const EVENTS: [(&str, &str); 4] = [
    ("run_started", "Run started"),
    ("run_succeeded", "Run succeeded"),
    ("run_failed", "Run failed"),
    ("run_blocked", "Run blocked"),
];
pub(super) struct Editor {
    draft: Value,
    original: Value,
    index: Option<usize>,
    error: String,
    board_project: Option<String>,
}

impl Editor {
    pub(super) fn dialog_width(&self) -> f32 {
        // Leave room for complete UUIDs in the two-column scope editor.
        if self.draft["type"] == "azure_devops" {
            864.
        } else {
            672.
        }
    }
    pub(super) fn dismiss_board_picker(&mut self) -> bool {
        self.board_project.take().is_some()
    }
}

fn provider(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "github_issues" => ("GitHub Issues", "github-logo"),
        "azure_devops" => ("Azure DevOps", "git-branch-fill"),
        "telegram" => ("Telegram", "telegram-logo"),
        "google_chat" => ("Google Chat", "chat-circle"),
        _ => ("Unsupported", "plugs"),
    }
}

fn connector(kind: &str) -> Value {
    let id = uuid::Uuid::new_v4().to_string();
    let (name, _) = provider(kind);
    if matches!(kind, "github_issues" | "azure_devops") {
        let mut source = json!(SourceConnector {
            id,
            label: name.into(),
            ..Default::default()
        });
        source["type"] = json!(kind);
        if kind == "azure_devops" {
            source["azure_devops"] = json!({"organization":"","repositories":[],"boards":[]});
        }
        return source;
    }
    let mut config = json!({"triggers":TRIGGERS.map(|(key,..)|key),"token_profile_ids":[]});
    if kind == "telegram" {
        config["chat_id"] = json!("");
        config["has_token"] = json!(false);
    } else {
        config["has_webhook_url"] = json!(false);
    }
    json!({"id":id,"type":kind,"label":name,"enabled":false,"events":EVENTS.map(|(key,_)|key),"config":config})
}

fn scope(text: &str) -> Value {
    let mut values = Vec::new();
    for token in text
        .split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
    {
        if !values.contains(&token) {
            values.push(token);
        }
    }
    json!(values)
}

fn trim_secret(obj: &mut Value, key: &str) {
    let secret = value_text(&obj[key]);
    if secret.trim().is_empty() {
        if let Some(map) = obj.as_object_mut() {
            map.remove(key);
        }
    } else {
        obj[key] = json!(secret.trim());
    }
}

fn github_only(sources: &[Value]) -> bool {
    !sources.is_empty()
        && sources
            .iter()
            .all(|source| source["type"] == "github_issues")
}

fn has_credential(saved: &Value, draft: &Value) -> bool {
    let same = |a: &Value, b: &Value| {
        value_text(a)
            .trim()
            .eq_ignore_ascii_case(value_text(b).trim())
    };
    saved["has_token"] == true
        && saved["id"] == draft["id"]
        && saved["type"] == draft["type"]
        && same(&saved["account"], &draft["account"])
        && (draft["type"] != "azure_devops"
            || same(
                &saved["azure_devops"]["organization"],
                &draft["azure_devops"]["organization"],
            ))
}

fn normalized(editor: &Editor, sources: &[Value]) -> anyhow::Result<Value> {
    use anyhow::ensure;
    let mut item = editor.draft.clone();
    item["label"] = json!(value_text(&item["label"]).trim());
    if item["type"] == "github_issues" || item["type"] == "azure_devops" {
        item["account"] = json!(value_text(&item["account"]).trim().to_ascii_lowercase());
        for key in ["issue_title_prefix", "release_issue_title_prefix"] {
            item[key] = json!(value_text(&item[key]).trim());
        }
        trim_secret(&mut item, "token");
        if item["type"] == "azure_devops" {
            azure::normalize(&mut item)?;
        }
        item["has_token"] = json!(has_credential(&editor.original, &item));
        let source: SourceConnector = serde_json::from_value(item.clone())?;
        source.validate()?;
        ensure!(
            source.has_token || source.token.is_some(),
            "Source connector token is required."
        );
    } else {
        let telegram = item["type"] == "telegram";
        let key = if telegram { "bot_token" } else { "webhook_url" };
        trim_secret(&mut item["config"], key);
        if telegram {
            item["config"]["chat_id"] = json!(value_text(&item["config"]["chat_id"]).trim());
        }
        let parsed: NotificationConnector = serde_json::from_value(item.clone())?;
        if parsed.enabled
            && item["config"]["triggers"]
                .as_array()
                .is_some_and(Vec::is_empty)
        {
            anyhow::bail!(
                "Select at least one {} trigger.",
                if github_only(sources) {
                    "GitHub"
                } else {
                    "workflow"
                }
            );
        }
        validate_connectors(&[parsed])?;
        if item["enabled"] == true {
            let ids = item["config"]["token_profile_ids"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            ensure!(
                !ids.is_empty()
                    && ids
                        .iter()
                        .all(|id| sources.iter().any(|source| source["id"] == *id)),
                "Select available {}.",
                if github_only(sources) {
                    "GitHub sources"
                } else {
                    "source connectors"
                }
            );
            if telegram {
                ensure!(
                    item["config"]["has_token"] == true || item["config"][key].is_string(),
                    "Bot token is required."
                );
            } else {
                ensure!(
                    item["config"]["has_webhook_url"] == true || item["config"][key].is_string(),
                    "Webhook URL is required."
                );
            }
        }
    }
    Ok(item)
}

fn connector_row(
    id: String,
    kind: &str,
    title: String,
    cx: &mut Context<Desktop>,
    action: impl Fn(&mut Desktop, &mut Context<Desktop>) + 'static,
) -> Stateful<Div> {
    let (_, glyph) = provider(kind);
    let logo = if kind == "google_chat" {
        static CHAT: std::sync::LazyLock<Arc<Image>> = std::sync::LazyLock::new(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Svg,
                include_bytes!("google-chat.svg").to_vec(),
            ))
        });
        img(CHAT.clone())
            .size(px(24.))
            .flex_none()
            .into_any_element()
    } else {
        icon(glyph, 24., 0xdededc).into_any_element()
    };
    row()
        .id(SharedString::from(id))
        .focusable()
        .tab_stop(true)
        .gap(px(12.))
        .w_full()
        .px(px(16.))
        .py(px(12.))
        .border_1()
        .border_color(rgb(0x4b4b49))
        .rounded(px(8.))
        .bg(rgb(0x272727))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(0x313131)))
        .child(logo)
        .child(
            label(title)
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            if !this.busy {
                action(this, cx);
                cx.notify();
            }
        }))
}

impl Desktop {
    fn connector_key(&self) -> &'static str {
        if matches!(self.page, Page::Sources) {
            SOURCE
        } else {
            NOTIFICATIONS
        }
    }

    pub(super) fn connectors_page(&self, cx: &mut Context<Self>) -> Div {
        let source = matches!(self.page, Page::Sources);
        let (title, description, glyph, empty, hint) = if source {
            (
                "Sources",
                "Configure where Factory discovers work.",
                "plugs",
                "No source connectors",
                "Add a GitHub Issues or Azure DevOps connector to discover work.",
            )
        } else {
            (
                "Notifications",
                "Choose which run updates each connector sends.",
                "bell",
                "No notification connectors",
                "Add a connector to receive run updates outside AI Factory.",
            )
        };
        let header = row()
            .justify_between()
            .mb(px(8.))
            .child(title_block(title, description))
            .child(
                button(
                    "add-connector",
                    "Add connector",
                    false,
                    cx,
                    |this, _, cx| {
                        if !this.busy {
                            this.preferences.picker = true;
                            cx.notify();
                        }
                    },
                )
                .flex_row_reverse()
                .child(icon("plus", 16., 0xe4e4e2))
                .px(px(12.))
                .h(px(38.))
                .rounded(px(6.)),
            );
        let mut list = col().gap(px(12.));
        let items = self.settings[self.connector_key()]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        if items.is_empty() {
            list = list.child(
                col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .py(px(48.))
                    .child(
                        row()
                            .justify_center()
                            .size(px(64.))
                            .mb(px(8.))
                            .rounded(px(12.))
                            .bg(rgb(0x272727))
                            .border_1()
                            .border_color(rgb(0x393937))
                            .child(icon(glyph, 28., 0x9c9c9a)),
                    )
                    .child(label(empty).font_weight(FontWeight::MEDIUM))
                    .child(muted(hint)),
            );
        }
        for (index, item) in items.iter().enumerate() {
            let name = value_text(&item["label"]);
            list = list.child(connector_row(
                format!("connector-{index}"),
                &value_text(&item["type"]),
                name,
                cx,
                move |this, cx| {
                    let draft = this.settings[this.connector_key()][index].clone();
                    this.edit_connector(draft, Some(index), cx);
                },
            ));
        }
        let inactive = !self.dirty || self.busy;
        let actions = row()
            .gap(px(12.))
            .justify_end()
            .child(
                button(
                    "save-connectors",
                    if self.busy {
                        "Saving…"
                    } else {
                        "Save changes"
                    },
                    true,
                    cx,
                    |this, _, cx| {
                        if this.dirty && !this.busy {
                            this.save(cx);
                        }
                    },
                )
                .px(px(12.))
                .h(px(38.))
                .rounded(px(6.))
                .when(inactive, |d| d.opacity(0.45)),
            )
            .child(
                button(
                    "discard-connectors",
                    "Discard changes",
                    false,
                    cx,
                    |this, _, cx| {
                        if this.dirty && !this.busy {
                            this.discard(cx);
                        }
                    },
                )
                .px(px(12.))
                .h(px(38.))
                .rounded(px(6.))
                .when(inactive, |d| d.opacity(0.45)),
            );
        col().gap(px(24.)).child(header).child(list).child(actions)
    }

    pub(super) fn picker(&self, cx: &mut Context<Self>) -> Div {
        let choices: &[&str] = if matches!(self.page, Page::Sources) {
            &["github_issues", "azure_devops"]
        } else {
            &["telegram", "google_chat"]
        };
        let mut body = col().gap(px(12.));
        for &kind in choices {
            body = body.child(connector_row(
                format!("new-{kind}"),
                kind,
                provider(kind).0.to_owned(),
                cx,
                move |this, cx| this.edit_connector(connector(kind), None, cx),
            ));
        }
        body
    }

    fn edit_connector(&mut self, draft: Value, index: Option<usize>, cx: &mut Context<Self>) {
        self.preferences.picker = false;
        let original = self.saved[self.connector_key()]
            .as_array()
            .and_then(|items| items.iter().find(|saved| saved["id"] == draft["id"]))
            .cloned()
            .unwrap_or_else(|| json!({"id":draft["id"]}));
        self.preferences.editor = Some(Editor {
            original,
            draft,
            index,
            error: String::new(),
            board_project: None,
        });
        self.clear_inputs();
        cx.notify();
    }

    fn apply_connector(&mut self, remove: bool, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let key = self.connector_key();
        let Some(editor) = self.preferences.editor.as_mut() else {
            return;
        };
        let sources = self.settings[SOURCE]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let item = if remove {
            Value::Null
        } else {
            match normalized(editor, sources) {
                Ok(item) => item,
                Err(err) => {
                    editor.error = err.to_string();
                    cx.notify();
                    return;
                }
            }
        };
        if !self.settings[key].is_array() {
            self.settings[key] = json!([]);
        }
        let Some(items) = self.settings[key].as_array_mut() else {
            return;
        };
        if editor.index.is_some() {
            let Some(index) = items.iter().position(|v| v["id"] == editor.original["id"]) else {
                editor.error = "Connector no longer available.".into();
                cx.notify();
                return;
            };
            if remove {
                items.remove(index);
            } else if items[index] == item {
                self.dismiss_preferences(cx);
                return;
            } else {
                items[index] = item;
            }
        } else if !remove {
            items.push(item);
        }
        self.dirty = self.settings != self.saved;
        self.dismiss_preferences(cx);
    }

    fn connector_field(
        &mut self,
        key: &'static str,
        name: &'static str,
        hint: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let config = matches!(key, "bot_token" | "chat_id" | "webhook_url");
        let masked = matches!(key, "bot_token" | "token" | "webhook_url");
        let list = matches!(
            key,
            "owners" | "authors" | "reviewers" | "pull_request_authors"
        );
        let item = &self.preferences.editor.as_ref().unwrap().draft;
        let raw = if key == "organization" {
            &item["azure_devops"][key]
        } else if config {
            &item["config"][key]
        } else {
            &item[key]
        };
        let text = match raw.as_array() {
            Some(arr) => arr.iter().map(value_text).collect::<Vec<_>>().join(", "),
            None => value_text(raw),
        };
        let control = self.input(
            format!("connector-{key}"),
            text,
            "",
            false,
            masked,
            window,
            cx,
            move |this, v, cx| {
                if let Some(editor) = this.preferences.editor.as_mut() {
                    let obj = if key == "organization" {
                        &mut editor.draft["azure_devops"]
                    } else if config {
                        &mut editor.draft["config"]
                    } else {
                        &mut editor.draft
                    };
                    obj[key] = if list { scope(&v) } else { Value::String(v) };
                    editor.error.clear();
                    cx.notify();
                }
            },
        );
        field(name, control, hint)
    }

    fn connector_toggle(
        &self,
        key: &'static str,
        title: &'static str,
        hint: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let on = self.preferences.editor.as_ref().unwrap().draft[key] == true;
        switch(key, title, hint, on, cx, move |this, _| {
            if let Some(editor) = this.preferences.editor.as_mut() {
                editor.draft[key] = json!(!on);
            }
        })
    }

    fn source_form(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let item = &self.preferences.editor.as_ref().unwrap().draft;
        let broad = item["review_all_open_pull_requests"] == true;
        let has_token = has_credential(&self.preferences.editor.as_ref().unwrap().original, item);
        let scope_checkbox = row()
            .id("review-all")
            .tab_index(0)
            .cursor_pointer()
            .items_start()
            .gap(px(8.))
            .focus_visible(|d| d.bg(rgb(0x393937)))
            .child(
                row()
                    .mt(px(2.))
                    .flex_shrink_0()
                    .size(px(16.))
                    .rounded(px(4.))
                    .border_1()
                    .border_color(rgb(if broad { 0xe76a30 } else { 0x686866 }))
                    .when(broad, |d| {
                        d.bg(rgb(0xe76a30)).child(icon("check", 14., 0xffffff))
                    }),
            )
            .child(
                label("Review all open PRs in configured owners")
                    .flex_1()
                    .min_w_0()
                    .whitespace_normal(),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(editor) = this.preferences.editor.as_mut() {
                    editor.draft["review_all_open_pull_requests"] = json!(!broad);
                    editor.error.clear();
                    cx.notify();
                }
            }));
        let mut account = self.connector_field("account","GitHub account","",window,cx)
            .child(scope_checkbox)
            .child(note("When off, only PRs with a review requested from this account are discovered. Applies only to PR review.").line_height(px(16.)));
        if broad {
            account=account.child(self.connector_field("pull_request_authors","Allowed PR authors","Separate GitHub logins with commas. Empty includes all authors in configured owners. Applies only when reviewing all open PRs.",window,cx));
        }
        let hint = "Separate GitHub logins with commas.";
        col().gap(px(24.))
            .child(row().items_start().gap(px(16.)).child(account).child(self.connector_field("token","API token","Leave blank to keep a configured token.",window,cx)))
            .child(note(if has_token{"Token configured"}else{"Token not configured"}))
            .child(row().items_start().gap(px(16.)).child(self.connector_field("owners","GitHub owners",hint,window,cx)).child(self.connector_field("authors","Allowed authors",hint,window,cx)))
            .child(row().items_start().gap(px(16.)).child(self.connector_field("reviewers","Allowed reviewers",hint,window,cx)).child(div().flex_1()))
            .child(row().items_start().gap(px(16.)).child(self.connector_field("issue_title_prefix","New issue title prefix","For New task on this source. Titles must start with this exact text after trimming outer whitespace. Letter case matters.",window,cx)).child(self.connector_field("release_issue_title_prefix","Release issue title prefix","For Release on this source. Titles must start with this exact text after trimming outer whitespace. Letter case matters.",window,cx)))
    }

    fn filter_group(
        &self,
        key: &'static str,
        name: &'static str,
        mut choices: Vec<(String, String)>,
        cx: &mut Context<Self>,
    ) -> Div {
        let item = &self.preferences.editor.as_ref().unwrap().draft;
        let selected = if key == "events" {
            &item[key]
        } else {
            &item["config"][key]
        };
        let selected = selected.as_array().map(Vec::as_slice).unwrap_or_default();
        let mut group = col().gap(px(12.)).child(label(name));
        if key == "token_profile_ids" {
            if choices.is_empty() {
                group = group.child(note(
                    "Add a source connector in Sources to enable this connector.",
                ));
            }
            for id in selected.iter().filter_map(Value::as_str) {
                if !choices.iter().any(|(v, _)| v == id) {
                    choices.push((id.to_owned(), format!("Unavailable source ({id})")));
                }
            }
        }
        for (value, title) in choices {
            let on = selected.iter().any(|v| v == &value);
            group = group.child(switch(
                format!("{key}-{value}"),
                title,
                "",
                on,
                cx,
                move |this, _| {
                    let Some(editor) = this.preferences.editor.as_mut() else {
                        return;
                    };
                    let item = &mut editor.draft;
                    let array = if key == "events" {
                        &mut item[key]
                    } else {
                        &mut item["config"][key]
                    };
                    if let Some(list) = array.as_array_mut() {
                        if on {
                            list.retain(|v| v != &value);
                        } else if !list.iter().any(|v| v == &value) {
                            list.push(json!(value));
                        }
                    }
                },
            ));
        }
        group
    }

    fn notification_form(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let item = &self.preferences.editor.as_ref().unwrap().draft;
        let telegram = item["type"] == "telegram";
        let configured = item["config"][if telegram {
            "has_token"
        } else {
            "has_webhook_url"
        }] == true;
        let mut body = col()
            .gap(px(24.))
            .child(self.connector_toggle("enabled", "Enabled", "", cx));
        if telegram {
            body = body
                .child(
                    row()
                        .items_start()
                        .gap(px(16.))
                        .child(self.connector_field(
                            "chat_id",
                            "Chat ID",
                            "Destination chat or channel ID.",
                            window,
                            cx,
                        ))
                        .child(self.connector_field(
                            "bot_token",
                            "Bot token",
                            "Leave blank to keep a configured token.",
                            window,
                            cx,
                        )),
                )
                .child(note(if configured {
                    "Token configured"
                } else {
                    "Token not configured"
                }));
        } else {
            body = body
                .child(self.connector_field(
                    "webhook_url",
                    "Webhook URL",
                    "Leave blank to keep a configured webhook.",
                    window,
                    cx,
                ))
                .child(note(if configured {
                    "Webhook configured"
                } else {
                    "Webhook not configured"
                }));
        }
        let sources = self.settings[SOURCE]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        body.child(self.filter_group(
            "events",
            "Run events",
            EVENTS.map(|(k, n)| (k.to_owned(), n.to_owned())).to_vec(),
            cx,
        ))
        .child(
            self.filter_group(
                "triggers",
                if github_only(sources) {
                    "GitHub triggers"
                } else {
                    "Workflow triggers"
                },
                TRIGGERS
                    .map(|(k, n, ..)| (k.to_owned(), n.to_owned()))
                    .to_vec(),
                cx,
            ),
        )
        .child(
            self.filter_group(
                "token_profile_ids",
                if github_only(sources) {
                    "GitHub sources"
                } else {
                    "Source connectors"
                },
                sources
                    .iter()
                    .map(|s| (value_text(&s["id"]), source_label(s, sources)))
                    .collect(),
                cx,
            ),
        )
    }

    pub(super) fn editor_form(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (&'static str, Div) {
        let editor = self.preferences.editor.as_ref().unwrap();
        let existing = editor.index.is_some();
        let kind = value_text(&editor.draft["type"]);
        let (name, _) = provider(&kind);
        let mut body = col().gap(px(24.)).child(muted(
            "Changes apply to this page. Use Save changes to save your settings.",
        ));
        let error = editor.error.clone();
        let supported = matches!(
            kind.as_str(),
            "github_issues" | "azure_devops" | "telegram" | "google_chat"
        );
        if supported {
            body = body
                .child(
                    row()
                        .items_start()
                        .gap(px(16.))
                        .child(field("Connector type", disabled_text(name), ""))
                        .child(self.connector_field("label", "Name", "", window, cx)),
                )
                .child(if kind == "github_issues" {
                    self.source_form(window, cx)
                } else if kind == "azure_devops" {
                    self.azure_form(window, cx)
                } else {
                    self.notification_form(window, cx)
                });
        } else {
            body = body.child(note(format!("Unsupported connector type: {kind}")));
        }
        if !error.is_empty() {
            body = body.child(label(error).text_color(rgb(0xdb8279)));
        }
        let actions = row()
            .justify_end()
            .gap(px(12.))
            .when(existing, |d| {
                d.child(button(
                    "remove-connector",
                    "Remove connector",
                    false,
                    cx,
                    |this, _, cx| this.apply_connector(true, cx),
                ))
            })
            .child(button(
                "cancel-connector",
                "Cancel",
                false,
                cx,
                |this, _, cx| {
                    this.dismiss_preferences(cx);
                },
            ))
            .when(supported, |d| {
                d.child(button(
                    "apply-connector",
                    "Apply changes",
                    true,
                    cx,
                    |this, _, cx| this.apply_connector(false, cx),
                ))
            });
        (
            if existing {
                "Edit connector"
            } else {
                "Configure new connector"
            },
            body.child(actions),
        )
    }
}

#[cfg(all(feature = "visual-tests", debug_assertions, target_os = "macos"))]
impl Desktop {
    pub(crate) fn visit_preferences(&mut self, page: usize, cx: &mut Context<Self>) {
        self.dismiss_preferences(cx);
        match page {
            6 => {
                self.navigate(Page::Notifications, cx);
                self.preferences.picker = true;
            }
            7 => {
                self.navigate(Page::Notifications, cx);
                self.edit_connector(connector("telegram"), None, cx);
            }
            8 => {
                self.navigate(Page::Sources, cx);
                self.edit_connector(connector("github_issues"), None, cx);
            }
            9 => {
                self.navigate(Page::Settings, cx);
                self.set_tab(true, cx);
            }
            10 => {
                self.set_tab(false, cx);
                // Capture an empty view without querying installed CLIs or account credentials.
                self.preferences.usage.visible = true;
            }
            12 => {
                self.navigate(Page::Sources, cx);
                self.edit_connector(azure::example(), None, cx);
            }
            _ => panic!("Unknown preferences page"),
        }
        cx.notify();
    }
}

#[cfg(test)]
fn edit(draft: Value) -> Editor {
    Editor {
        original: draft.clone(),
        draft,
        index: Some(0),
        error: String::new(),
        board_project: None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn github_scope_and_token_are_account_scoped() {
        assert_eq!(scope("A,  b,,a  "), json!(["a", "b"]));
        let mut source = connector("github_issues");
        source["account"] = json!("alice");
        source["has_token"] = json!(true);
        source["token"] = json!(" ");
        let mut editor = edit(source);
        assert!(normalized(&editor, &[]).unwrap().get("token").is_none());
        editor.draft["account"] = json!("bob");
        assert!(normalized(&editor, &[]).is_err());
    }
    #[::core::prelude::v1::test]
    fn both_destinations_require_live_source_and_keep_replacement_until_save() {
        for kind in ["telegram", "google_chat"] {
            let mut item = connector(kind);
            item["enabled"] = json!(true);
            let secret = if kind == "telegram" {
                "bot_token"
            } else {
                "webhook_url"
            };
            if kind == "telegram" {
                item["config"]["chat_id"] = json!("42");
            }
            item["config"][secret] = json!("pending");
            item["config"]["token_profile_ids"] = json!(["abc"]);
            let editor = edit(item);
            assert!(normalized(&editor, &[]).is_err());
            assert_eq!(
                normalized(&editor, &[json!({"id":"abc"})]).unwrap()["config"][secret],
                "pending"
            );
        }
    }

    #[::core::prelude::v1::test]
    fn disabled_connectors_keep_future_configuration_without_requesting_a_secret() {
        for kind in ["telegram", "google_chat"] {
            let mut item = connector(kind);
            assert_eq!(item["enabled"], false);
            assert_eq!(item["config"]["triggers"].as_array().unwrap().len(), 4);
            assert_eq!(item["events"].as_array().unwrap().len(), 4);
            item["events"] = json!([]);
            item["config"]["triggers"] = json!([]);
            assert!(normalized(&edit(item.clone()), &[]).is_ok());
            item["enabled"] = json!(true);
            assert!(normalized(&edit(item), &[]).is_err());
        }
    }

    #[::core::prelude::v1::test]
    fn new_github_source_scopes_and_prefixes_round_trip() {
        let mut source = connector("github_issues");
        source["account"] = json!(" ALICE ");
        source["has_token"] = json!(true);
        source["review_all_open_pull_requests"] = json!(true);
        source["pull_request_authors"] = scope("ALICE,bob,bOB");
        source["issue_title_prefix"] = json!("  [Work] ");
        let mut editor = edit(source);
        editor.draft["token"] = json!("fixture");
        let draft = normalized(&editor, &[]).unwrap();
        assert_eq!(draft["issue_title_prefix"], "[Work]");
        assert_eq!(draft["release_issue_title_prefix"], "[RELEASE]");
        assert_eq!(draft["pull_request_authors"], json!(["alice", "bob"]));
        assert_eq!(draft["account"], "alice");
        editor.draft["issue_title_prefix"] = json!(" ");
        assert!(normalized(&editor, &[]).is_err());
    }
}
