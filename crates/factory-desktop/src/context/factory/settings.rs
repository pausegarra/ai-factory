use super::*;
use factory_core::{AgentAccount, ImportReport};
mod agents;
mod connectors;
mod usage;

#[derive(Default)]
pub(super) struct Preferences {
    agents: bool,
    accounts: Vec<AgentAccount>,
    loading: bool,
    request: uuid::Uuid,
    mutating: bool,
    account_label: String,
    assignment: Option<String>,
    paths: [String; 2],
    file_request: uuid::Uuid,
    report: Option<ImportReport>,
    picker: bool,
    editor: Option<connectors::Editor>,
    usage: usage::Usage,
    dialog_focus: Option<FocusHandle>,
    modal: Option<FocusHandle>,
}

fn note(text: impl Into<SharedString>) -> Div {
    div()
        .whitespace_normal()
        .min_w_0()
        .max_w_full()
        .text_size(px(12.))
        .line_height(px(20.))
        .text_color(rgb(0x929290))
        .child(text.into())
}

fn caption(text: impl Into<SharedString>) -> Div {
    note(text)
        .text_color(rgb(0xd1d1cf))
        .font_weight(FontWeight::MEDIUM)
}

fn field(text: impl Into<SharedString>, control: impl IntoElement, hint: &str) -> Div {
    col()
        .flex_1()
        .min_w_0()
        .gap(px(8.))
        .child(caption(text))
        .child(control)
        .when(!hint.is_empty(), |d| {
            d.child(note(hint.to_owned()).line_height(px(16.)))
        })
}

fn intro(
    window: &Window,
    glyph: &'static str,
    title: &'static str,
    description: &'static str,
) -> Div {
    row()
        .min_w_0()
        .w_full()
        .items_start()
        .gap(px(16.))
        .child(
            row()
                .justify_center()
                .size(px(40.))
                .flex_shrink_0()
                .bg(rgb(0x272727))
                .rounded(px(8.))
                .border_1()
                .border_color(rgb(0x393937))
                .child(icon(glyph, 20., 0x9c9c9a)),
        )
        .child(
            col()
                .flex_1()
                .min_w_0()
                .gap(px(4.))
                .child(
                    label(title)
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(
                    note(description)
                        .w_full()
                        .when(window.viewport_size().width <= px(1200.), |d| {
                            d.max_w(px(480.))
                        }),
                ),
        )
}

fn card() -> Div {
    panel()
        .w_full()
        .min_w_0()
        .rounded(px(8.))
        .flex_shrink_0()
        .p(px(24.))
        .gap(px(24.))
}

fn switch(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    description: &'static str,
    on: bool,
    cx: &mut Context<Desktop>,
    change: impl Fn(&mut Desktop, &mut Context<Desktop>) + 'static,
) -> Stateful<Div> {
    row()
        .id(id.into())
        .focusable()
        .tab_stop(true)
        .focus_visible(|d| d.bg(rgb(0x393937)))
        .cursor_pointer()
        .gap(px(24.))
        .justify_between()
        .child(
            col()
                .flex_1()
                .min_w_0()
                .child(caption(title))
                .when(!description.is_empty(), |d| {
                    d.child(note(description).mt(px(4.)))
                }),
        )
        .child(
            row()
                .flex_shrink_0()
                .w(px(36.))
                .h(px(20.))
                .p(px(3.))
                .rounded_full()
                .bg(rgb(if on { 0xe76a30 } else { 0x444442 }))
                .when(on, |d| d.justify_end())
                .child(div().size(px(14.)).rounded_full().bg(rgb(0xffffff))),
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            if !this.busy {
                change(this, cx);
                cx.notify();
            }
        }))
}

fn value_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn title_block(title: &'static str, description: &'static str) -> Div {
    col()
        .gap(px(8.))
        .child(heading(title).text_size(px(30.)).line_height(px(36.)))
        .child(muted(description).text_size(px(14.)))
}

fn disabled_text(text: impl Into<SharedString>) -> Div {
    note(text)
        .bg(rgb(0x272727))
        .px(px(12.))
        .py(px(8.))
        .rounded(px(6.))
        .border_1()
        .border_color(rgb(0x3a3a38))
}

fn source_label(source: &Value, sources: &[Value]) -> String {
    let mut name = format!(
        "{} (@{})",
        value_text(&source["label"]),
        value_text(&source["account"])
    );
    if sources.iter().any(|s| {
        s["id"] != source["id"]
            && s["label"] == source["label"]
            && s["account"] == source["account"]
    }) {
        name += &format!(" ({})", value_text(&source["id"]));
    }
    name
}

impl Desktop {
    pub(super) fn settings_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if matches!(self.page, Page::Sources | Page::Notifications) {
            return self.connectors_page(cx).into_any_element();
        }
        let agents = self.preferences.agents;
        let locked = self.busy || self.preferences.mutating;
        let mut tabs = row()
            .gap(px(4.))
            .p(px(4.))
            .rounded(px(6.))
            .border_1()
            .border_color(rgb(0x333331));
        for (is_agent, name) in [(false, "General"), (true, "Agents")] {
            tabs = tabs.child(
                row()
                    .id(name)
                    .focusable()
                    .tab_stop(agents == is_agent)
                    .cursor_pointer()
                    .px(px(12.))
                    .py(px(4.))
                    .rounded(px(4.))
                    .when(agents == is_agent, |d| d.bg(rgb(0x313131)))
                    .child(note(name).text_color(rgb(if agents == is_agent {
                        0xcfcfcd
                    } else {
                        0x8c8c8a
                    })))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_tab(is_agent, cx)))
                    .on_key_down(cx.listener(move |this, e: &KeyDownEvent, _, cx| {
                        match e.keystroke.key.as_str() {
                            "home" => this.set_tab(false, cx),
                            "end" => this.set_tab(true, cx),
                            "left" | "right" => this.set_tab(!is_agent, cx),
                            _ => return,
                        }
                        cx.stop_propagation();
                    })),
            );
        }
        let header = row()
            .justify_between()
            .gap(px(24.))
            .child(
                col()
                    .gap(px(8.))
                    .child(
                        note("YOUR FACTORY ENGINE")
                            .line_height(px(16.))
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(title_block(
                        "Settings",
                        "Connect Source connectors. Shape how your team works.",
                    )),
            )
            .child(
                row()
                    .gap(px(12.))
                    .when(self.dirty, |d| {
                        d.child(button(
                            "discard-settings",
                            "Discard",
                            false,
                            cx,
                            |this, _, cx| {
                                if !this.busy {
                                    this.discard(cx);
                                }
                            },
                        ))
                    })
                    .child(
                        button(
                            "save-settings",
                            if self.busy && !self.preferences.mutating {
                                "Saving…"
                            } else {
                                "Save changes"
                            },
                            true,
                            cx,
                            |this, _, cx| {
                                if this.dirty && !this.busy && !this.preferences.mutating {
                                    this.save(cx);
                                }
                            },
                        )
                        .flex_row_reverse()
                        .child(icon("floppy-disk", 17., 0xffffff))
                        .px(px(12.))
                        .h(px(38.))
                        .rounded(px(6.))
                        .when(!self.dirty || locked, |d| d.opacity(0.45)),
                    ),
            );
        let body = if agents {
            self.agents_settings(window, cx)
        } else {
            self.general(window, cx)
        };
        col()
            .gap(px(24.))
            .child(header.mb(px(8.)))
            .child(row().child(tabs))
            .child(body)
            .into_any_element()
    }

    fn set_tab(&mut self, agents: bool, cx: &mut Context<Self>) {
        self.preferences.agents = agents;
        self.preferences.file_request = uuid::Uuid::nil();
        self.preferences.assignment = None;
        if agents {
            self.load_accounts(cx);
        }
        cx.notify();
    }

    fn general(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let path = value_text(&self.snapshot["service"]["app_data_dir"]);
        let workspace=card().child(intro(window, "folder","Temporary workspaces","Repositories are cloned automatically from GitHub for each run. No local repository setup is needed."))
            .child(col().child(note(format!("{}/workspaces/<run-id>",path.trim_end_matches(['/', '\\']))).font_family("Menlo").line_height(px(16.))).child(note("Workspaces are deleted after success, failure, or cancellation. Logs, results, and declared artifacts are kept outside temporary workspaces.").line_height(px(16.))));
        let commands = [
            ("codex", "Codex CLI"),
            ("opencode", "OpenCode CLI"),
            ("antigravity", "Antigravity CLI"),
            ("git", "Git"),
        ];
        let mut tools=card().child(intro(window, "terminal","Agents and tools","Enter each installed CLI command or absolute path. Manage Codex accounts in Agents. OpenCode and Antigravity use their CLI accounts."));
        let mut grid = col().gap(px(16.));
        for chunk in commands.chunks(3) {
            let mut line = row().items_start().gap(px(16.));
            for &(key, name) in chunk {
                let input = self.input(
                    format!("command-{key}"),
                    value_text(&self.settings["commands"][key]),
                    "",
                    false,
                    false,
                    window,
                    cx,
                    move |this, v, cx| {
                        this.settings["commands"][key] = Value::String(v);
                        this.dirty = this.settings != this.saved;
                        cx.notify();
                    },
                );
                line = line.child(field(name, input, ""));
            }
            for _ in chunk.len()..3 {
                line = line.child(div().flex_1());
            }
            grid = grid.child(line);
        }
        tools = tools.child(grid);
        let mut execution=card().child(intro(window, "sliders","Execution","All runs share the global limit. Each trigger also has its own ceiling. Extra runs wait in the queue. Trigger limits can add up to more than the global limit. These limits do not reserve slots for a trigger."));
        let mut capacity = col().gap(px(16.));
        for pair in [
            ("max_concurrent", "Concurrent tasks"),
            ("new_issue", "New issue concurrent tasks"),
            ("pr_review", "PR review concurrent tasks"),
            ("pr_approved", "PR approved concurrent tasks"),
            ("release", "Release concurrent tasks"),
            ("poll_interval_seconds", "GitHub poll interval · seconds"),
        ]
        .chunks(2)
        {
            let mut line = row().items_start().gap(px(16.));
            for &(key, name) in pair {
                let trigger = !matches!(key, "max_concurrent" | "poll_interval_seconds");
                let current = if trigger {
                    &self.settings["trigger_max_concurrent"][key]
                } else {
                    &self.settings[key]
                };
                let inherited = trigger && current.is_null();
                let control = if inherited {
                    disabled_text(value_text(&self.settings["max_concurrent"])).into_any_element()
                } else {
                    self.input(
                        format!("capacity-{key}"),
                        value_text(current),
                        "",
                        false,
                        false,
                        window,
                        cx,
                        move |this, v, cx| {
                            let n = json!(v.trim().parse::<u64>().unwrap_or_default());
                            if trigger {
                                this.settings["trigger_max_concurrent"][key] = n;
                            } else {
                                this.settings[key] = n;
                            }
                            this.dirty = this.settings != this.saved;
                            cx.notify();
                        },
                    )
                };
                let hint = match key {
                    "max_concurrent" => "From 1 to 64. Defaults to 4.",
                    "poll_interval_seconds" => "Time between event checks.",
                    _ => "From 1 to 64. Uses the global limit unless you set a value.",
                };
                let mut cell = field(name, control, hint);
                if trigger {
                    let trigger_name = match key {
                        "new_issue" => "new issue",
                        "release" => "release",
                        "pr_review" => "PR review",
                        _ => "PR approved",
                    };
                    cell = cell.child(switch(
                        format!("inherit-{key}"),
                        format!("Use global capacity for {trigger_name}"),
                        "",
                        inherited,
                        cx,
                        move |this, _| {
                            if inherited {
                                this.settings["trigger_max_concurrent"][key] =
                                    this.settings["max_concurrent"].clone();
                            } else if let Some(map) =
                                this.settings["trigger_max_concurrent"].as_object_mut()
                            {
                                map.remove(key);
                            }
                            this.clear_inputs();
                            this.dirty = this.settings != this.saved;
                        },
                    ));
                }
                line = line.child(cell);
            }
            capacity = capacity.child(line);
        }
        execution = execution.child(capacity);
        for (key, name, detail) in [
            (
                "issue_node_comments_enabled",
                "Automatic issue comments",
                "Post node results to GitHub issues for all accounts in this installation. Turning this off pauses pending comments; turning it back on resumes them.",
            ),
            (
                "codex_yolo",
                "Codex YOLO mode",
                "Run all Codex steps without sandboxing or approval prompts, with full filesystem and network access. macOS permissions still apply.",
            ),
            (
                "start_at_login",
                "Launch at login",
                "AI Factory will be ready when you sign in.",
            ),
        ] {
            let on = self.settings[key]
                .as_bool()
                .unwrap_or(key == "issue_node_comments_enabled");
            execution = execution.child(
                switch(key, name, detail, on, cx, move |this, _| {
                    this.settings[key] = json!(!on);
                    this.dirty = this.settings != this.saved;
                })
                .border_t_1()
                .border_color(rgb(0x313131))
                .pt(px(20.)),
            );
        }
        col().gap(px(24.)).w_full().min_w_0().child(workspace).child(tools).child(execution).child(self.import_section(window,cx))
            .child(row().gap(px(16.)).items_start().child(icon("folder",20.,0x9c9c9a)).child(col().flex_1().min_w_0().gap(px(4.)).child(label("Your data stays local")).child(note("SQLite, settings, memory, sessions and workspaces live in the application data directory.")).child(note(path).font_family("Menlo"))))
    }

    fn import_section(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let locked = self.dirty || self.busy;
        let mut section = card().child(intro(
            window,
            "archive",
            "Import previous daemon",
            "Bring over your settings and history. Original files stay untouched.",
        ));
        let mut inputs = row().items_start().gap(px(16.));
        for (index, title, hint, placeholder) in [
            (
                0,
                "Previous YAML config",
                "Optional. Replaces current settings.",
                "/path/config.yaml",
            ),
            (
                1,
                "Previous SQLite database",
                "Optional. Adds history to this app.",
                "/path/state.db",
            ),
        ] {
            let value = self.preferences.paths[index].clone();
            let input = if locked {
                disabled_text(value).into_any_element()
            } else {
                self.input(
                    format!("import-{index}"),
                    value,
                    placeholder,
                    false,
                    false,
                    window,
                    cx,
                    move |this, v, cx| {
                        this.preferences.file_request = uuid::Uuid::nil();
                        this.preferences.paths[index] = v;
                        cx.notify();
                    },
                )
            };
            let choose = row()
                .id(("choose-import", index))
                .cursor_pointer()
                .p(px(8.))
                .child(icon("folder-open", 18., 0xcfcfcd))
                .when(locked, |d| d.opacity(0.45))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.dirty || this.busy {
                        return;
                    }
                    let request = uuid::Uuid::new_v4();
                    this.preferences.file_request = request;
                    let dialog = rfd::AsyncFileDialog::new();
                    let file = if index == 0 {
                        dialog
                            .set_title("Choose config.yaml")
                            .add_filter("YAML", &["yaml", "yml"])
                    } else {
                        dialog
                            .set_title("Choose previous SQLite database")
                            .add_filter("SQLite", &["db", "sqlite", "sqlite3"])
                    };
                    let selection = file.pick_file();
                    cx.spawn(async move |this, cx| {
                        let Some(path) = selection.await else {
                            return;
                        };
                        let _ = this.update(cx, |this, cx| {
                            if this.preferences.file_request != request || this.busy || this.dirty {
                                return;
                            }
                            this.preferences.paths[index] = path.path().display().to_string();
                            this.clear_inputs();
                            cx.notify();
                        });
                    })
                    .detach();
                }));
            inputs = inputs.child(field(
                title,
                row()
                    .gap(px(8.))
                    .child(div().flex_1().min_w_0().child(input))
                    .child(choose),
                hint,
            ));
        }
        section = section.child(inputs).child(
            row()
                .justify_between()
                .child(note(if self.dirty {
                    "Save or discard changes before importing."
                } else {
                    "Choose at least one file to import."
                }))
                .child(
                    button("import-data", "Import data", false, cx, |this, _, cx| {
                        this.import_files(cx)
                    })
                    .when(
                        locked || self.preferences.paths.iter().all(|s| s.trim().is_empty()),
                        |d| d.opacity(0.45),
                    ),
                ),
        );
        if let Some(report) = &self.preferences.report {
            section = section.child(
                col()
                    .child(note(format!(
                        "{} {} imported.{}",
                        report.runs_imported,
                        if report.runs_imported == 1 {
                            "run"
                        } else {
                            "runs"
                        },
                        if report.settings_imported {
                            " Settings imported."
                        } else {
                            ""
                        }
                    )))
                    .children(
                        report
                            .archive_path
                            .as_ref()
                            .map(|path| note(format!("Archived copy · {path}"))),
                    )
                    .children(report.warnings.iter().cloned().map(note)),
            );
        }
        section
    }

    fn import_files(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.dirty {
            return;
        }
        let [config, db] = self
            .preferences
            .paths
            .clone()
            .map(|s| (!s.trim().is_empty()).then(|| s.trim().into()));
        if config.is_none() && db.is_none() {
            return;
        }
        self.busy = true;
        self.preferences.report = None;
        self.preferences.file_request = uuid::Uuid::nil();
        let factory = self.factory.clone();
        self.task(cx,async move {tokio::task::spawn_blocking(move||factory.import_legacy(config,db)).await?},|this,result,cx|{
            this.busy=false;
            match result{
                Ok(report)=>{
                    this.preferences.report=Some(report);
                    this.notice="Data imported.".into();
                    this.reload_settings(cx);
                    this.refresh(cx);
                }
                Err(err)=>this.notice=format!("Could not import data. {err}"),
            }
            cx.notify();
        });
        cx.notify();
    }
}
