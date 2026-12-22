use super::*;
use factory_core::{IssueRepositoryStatus, terminal_for_deletion};

/// Preserve definition order among simultaneously ready steps. Malformed legacy
/// snapshots still expose every node in the original order.
fn ordered(detail: &RunDetail) -> Vec<&NodeRun> {
    let fallback = || detail.nodes.iter().collect();
    let mut remaining: HashMap<_, _> = detail.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    if remaining.len() != detail.nodes.len()
        || detail.flow.nodes.len() != remaining.len()
        || detail.flow.nodes.iter().any(|n| {
            !remaining.contains_key(n.id.as_str())
                || n.depends_on
                    .iter()
                    .any(|d| !remaining.contains_key(d.as_str()))
        })
    {
        return fallback();
    }
    let mut ordered = Vec::new();
    while !remaining.is_empty() {
        let Some(node) = detail.flow.nodes.iter().find(|node| {
            remaining.contains_key(node.id.as_str())
                && node
                    .depends_on
                    .iter()
                    .all(|d| !remaining.contains_key(d.as_str()))
        }) else {
            return fallback();
        };
        ordered.push(remaining.remove(node.id.as_str()).unwrap());
    }
    ordered
}
fn duration(start: Option<&str>, end: Option<&str>) -> String {
    let parse = |s: &str| DateTime::parse_from_rfc3339(s).ok();
    let Some(start) = start.and_then(parse) else {
        return "—".into();
    };
    let end = end
        .and_then(parse)
        .unwrap_or_else(|| Local::now().fixed_offset());
    let seconds = (end - start).num_seconds().max(0);
    if seconds < 60 {
        format!("{seconds}s")
    } else {
        format!("{}m {}s", seconds / 60, seconds % 60)
    }
}
#[derive(Clone, Copy)]
enum RunAction {
    Cancel,
    Retry,
    Delete,
}

enum ActionResult {
    Refresh,
    Open(String),
    Deleted,
}

impl Desktop {
    pub(super) fn open_run(&mut self, id: String, cx: &mut Context<Self>) {
        self.navigate(Page::Runs, cx);
        self.history.detail = Some(Session {
            id,
            loading: false,
            pending: false,
            processing: false,
            view: None,
            load_error: String::new(),
            node: String::new(),
            raw: false,
            follow: true,
            logs: Default::default(),
            scroll: ListState::new(0, ListAlignment::Top, px(160.)),
            expanded: Default::default(),
            show_result: false,
        });
        self.refresh_detail(cx);
    }

    pub(in crate::context::factory) fn refresh_detail(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.history.detail.as_mut() else {
            return;
        };
        if session.loading {
            session.pending = true;
            return;
        }
        session.loading = true;
        let ticket = self.history.serial;
        let id = session.id.clone();
        let node = session.node.clone();
        let offset = session.logs.offset;
        let factory = self.factory.clone();
        self.task(
            cx,
            async move {
                tokio::task::spawn_blocking(move || {
                    let view = factory.run_view(&id)?;
                    let logs = if let RunView::Available { detail } = &view
                        && detail.nodes.iter().any(|n| n.id == node)
                    {
                        Some(factory.logs(&id, &node, offset))
                    } else {
                        None
                    };
                    Ok((view, node, logs))
                })
                .await?
            },
            move |this, result, cx| {
                if ticket != this.history.serial {
                    return;
                }
                let Some(session) = this.history.detail.as_mut() else {
                    return;
                };
                session.loading = false;
                session.load_error.clear();
                match result {
                    Err(error) => {
                        session.load_error = format!("Could not load run details. {error}")
                    }
                    Ok((view, requested, logs)) => {
                        if let RunView::Available { detail } = &view {
                            if !detail.nodes.iter().any(|n| n.id == session.node) {
                                let nodes = ordered(detail);
                                if let Some(selected) = nodes
                                    .iter()
                                    .find(|n| Some(&n.id) == detail.run.current_step.as_ref())
                                    .or_else(|| nodes.first())
                                {
                                    session.select(selected.id.clone());
                                    session.pending = true;
                                }
                            }
                            if requested == session.node
                                && session.logs.offset == offset
                                && let Some(result) = logs
                            {
                                match result {
                                    Ok(chunk) => {
                                        if chunk.next_offset < offset {
                                            session.logs = Default::default();
                                            session.scroll.reset(0);
                                            session.pending = true;
                                        } else {
                                            session.logs.append(
                                                &chunk.text,
                                                chunk.next_offset,
                                                chunk.eof,
                                            );
                                            let previous = session.scroll.item_count();
                                            let current = session.logs.entries.len();
                                            if current > previous {
                                                session
                                                    .scroll
                                                    .splice(previous..previous, current - previous);
                                            }
                                            if previous > 0 {
                                                session
                                                    .scroll
                                                    .remeasure_items(previous - 1..previous);
                                            }
                                            if !chunk.text.is_empty() && session.follow {
                                                session.scroll.scroll_to_end();
                                            }
                                            session.pending |=
                                                !chunk.eof && chunk.next_offset > offset;
                                        }
                                    }
                                    Err(e) => {
                                        session.load_error = format!("Could not read run logs. {e}")
                                    }
                                }
                            }
                        } else {
                            session.select(String::new());
                        }
                        session.view = Some(view);
                    }
                }
                if std::mem::take(&mut session.pending) {
                    this.refresh_detail(cx);
                }
            },
        );
    }

    fn perform_run_action(&mut self, action: RunAction, cx: &mut Context<Self>) {
        let Some(session) = self.history.detail.as_mut() else {
            return;
        };
        if session.processing {
            return;
        }
        session.processing = true;
        self.notice.clear();
        let id = session.id.clone();
        let factory = self.factory.clone();
        let ticket = self.history.serial;
        self.task(
            cx,
            async move {
                tokio::task::spawn_blocking(move || match action {
                    RunAction::Cancel => factory.cancel(&id).map(|_| ActionResult::Refresh),
                    RunAction::Retry => factory.retry(&id).map(ActionResult::Open),
                    RunAction::Delete => factory.delete_run(&id).map(|outcome| match outcome {
                        DeleteRunOutcome::Deleted { .. } => ActionResult::Deleted,
                        DeleteRunOutcome::Pending { .. } => ActionResult::Refresh,
                    }),
                })
                .await?
            },
            move |this, result, cx| {
                this.refresh(cx);
                if ticket != this.history.serial {
                    return;
                }
                let Some(session) = this.history.detail.as_mut() else {
                    return;
                };
                session.processing = false;
                match result {
                    Ok(ActionResult::Deleted) => {
                        this.navigate(Page::Runs, cx);
                        this.notice = "Run deleted.".into();
                    }
                    Ok(ActionResult::Open(next)) => this.open_run(next, cx),
                    Ok(ActionResult::Refresh) => this.refresh_detail(cx),
                    Err(e) => {
                        let verb = match action {
                            RunAction::Cancel => "cancel",
                            RunAction::Retry => "retry",
                            RunAction::Delete => "delete",
                        };
                        this.notice = format!("Could not {verb} run. {e}");
                        this.refresh_detail(cx);
                    }
                }
            },
        );
        cx.notify();
    }

    fn confirm_run_deletion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = &self.history.detail else {
            return;
        };
        let Some(RunView::Available { detail }) = &session.view else {
            return;
        };
        let run = &detail.run;
        if session.processing || !terminal_for_deletion(&run.status) {
            return;
        }
        let ticket = self.history.serial;
        let warning = format!(
            "{}\n{} #{} · Attempt {}\n{}\n\nThis permanently deletes this run and its local logs, results, artifacts, memory and remaining workspace. This cannot be undone. GitHub resources, other runs and shared import archives are kept. If no other attempts remain, eligible work can run again on the next sync.",
            run.title, run.repository, run.number, run.attempt, run.id
        );
        let response = window.prompt(
            PromptLevel::Warning,
            "Delete run?",
            Some(&warning),
            &[
                PromptButton::Cancel("Cancel".into()),
                PromptButton::Other("Delete run".into()),
            ],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if let Ok(1) = response.await {
                let _ = this.update(cx, |this, cx| {
                    if this.history.serial == ticket {
                        this.perform_run_action(RunAction::Delete, cx);
                    }
                });
            }
        })
        .detach();
    }
}

fn warning(text: impl Into<SharedString>) -> Div {
    caption(text)
        .text_color(rgb(0xe4b48f))
        .border_1()
        .border_color(rgb(0x745139))
        .bg(rgb(0x272727))
        .rounded(px(6.))
        .p(px(12.))
}

impl Session {
    fn select(&mut self, node: String) {
        self.node = node;
        self.logs = Default::default();
        self.scroll = ListState::new(0, ListAlignment::Top, px(160.));
        self.expanded.clear();
        self.show_result = false;
    }

    pub(super) fn render_detail(
        &self,
        window: &mut Window,
        cx: &mut Context<Desktop>,
    ) -> AnyElement {
        let mut content = col().w_full().gap(px(16.)).child(row().child(link(
            "back-runs",
            "←   All runs",
            cx,
            |this, cx| this.navigate(Page::Runs, cx),
        )));
        if !self.load_error.is_empty() {
            content = content.child(
                row()
                    .gap(px(12.))
                    .child(warning(self.load_error.clone()))
                    .child(link("reload-run", "Retry", cx, |this, cx| {
                        this.refresh_detail(cx)
                    })),
            );
        }
        let detail = match &self.view {
            None => {
                return content
                    .child(div().h(px(256.)).rounded(px(8.)).bg(rgb(0x272727)))
                    .into_any_element();
            }
            Some(RunView::Missing) => {
                return content
                    .child(caption("This run is no longer available."))
                    .into_any_element();
            }
            Some(RunView::Deleting { deletion }) => {
                return content
                    .child(heading("Deletion pending"))
                    .child(title(deletion.title.clone()))
                    .child(caption(format!(
                        "{} #{} · Attempt {} · {}",
                        deletion.repository, deletion.number, deletion.attempt, self.id
                    )))
                    .child(warning(format!(
                        "{} Some files may already be deleted. There is no restoration.",
                        deletion
                            .last_error
                            .as_deref()
                            .unwrap_or("Cleanup is pending.")
                    )))
                    .child(caption("Retry deletion to finish cleanup."))
                    .child(row().child(button(
                        "retry-deletion",
                        if self.processing {
                            "Deleting…"
                        } else {
                            "Retry deletion"
                        },
                        false,
                        cx,
                        |this, _, cx| this.perform_run_action(RunAction::Delete, cx),
                    )))
                    .into_any_element();
            }
            Some(RunView::Available { detail }) => detail,
        };
        let run = &detail.run;
        let running = active(&run.status);
        let eligible = terminal_for_deletion(&run.status);
        let trigger = TRIGGERS
            .iter()
            .find(|t| t.0 == run.trigger_id)
            .map(|t| t.1)
            .unwrap_or(&run.trigger_id);
        let action = if self.processing {
            "Processing…"
        } else if running {
            "Cancel"
        } else {
            "Retry"
        };
        let actions = col()
            .gap(px(8.))
            .child(
                row()
                    .gap(px(12.))
                    .child(badge(&run.status))
                    .child(
                        button("run-action", action, false, cx, move |this, _, cx| {
                            this.perform_run_action(
                                if running {
                                    RunAction::Cancel
                                } else {
                                    RunAction::Retry
                                },
                                cx,
                            )
                        })
                        .child(icon(
                            if running { "stop" } else { "arrow-clockwise" },
                            16.,
                            0xc7c7c5,
                        )),
                    )
                    .child(
                        button(
                            "delete-run",
                            "Delete run",
                            false,
                            cx,
                            Desktop::confirm_run_deletion,
                        )
                        .border_color(rgb(0x654636))
                        .text_color(rgb(0xe6a589))
                        .when(!eligible || self.processing, |el| el.opacity(0.45)),
                    ),
            )
            .when(!eligible, |el| {
                el.child(caption(if running {
                    "Cancel this run before deleting it."
                } else {
                    "This run cannot be deleted in its current state."
                }))
            });
        content = content.child(
            row()
                .gap(px(24.))
                .mb(px(16.))
                .child(page_title(
                    format!("{} · #{}", run.repository, run.number),
                    run.title.clone(),
                    format!(
                        "{trigger} · Attempt {} · {}",
                        run.attempt,
                        date(&run.created_at)
                    ),
                    false,
                ))
                .child(actions),
        );
        if let Some(error) = &run.error {
            content = content.child(warning(error.clone()));
        }
        if let Some(work) = &detail.issue_work
            && !work.repositories.is_empty()
        {
            content = content.child(
                panel()
                    .child(
                        panel_head()
                            .child(title("Affected repositories"))
                            .child(caption(if work.parent_closed {
                                "Parent issue closed"
                            } else {
                                "Parent issue pending"
                            })),
                    )
                    .child(
                        footer()
                            .child(title("Repository").flex_1())
                            .child(title("Scope").flex_1())
                            .child(title("Publication").flex_1()),
                    )
                    .children(work.repositories.iter().map(|r| {
                        let status =
                            r.pull_request
                                .map(|n| format!("PR #{n}"))
                                .unwrap_or_else(|| {
                                    match r.status {
                                        IssueRepositoryStatus::Selected => "Selected",
                                        IssueRepositoryStatus::Pending => "Publication pending",
                                        IssueRepositoryStatus::Published => "Published",
                                        IssueRepositoryStatus::NoChanges => "No changes",
                                    }
                                    .into()
                                });
                        let subs = r
                            .sub_issues
                            .iter()
                            .map(|n| format!("#{n}"))
                            .collect::<Vec<_>>()
                            .join(", ");
                        footer()
                            .child(caption(r.repository.clone()).flex_1())
                            .child(caption(format!("Subissues {subs}")).flex_1())
                            .child(caption(status).flex_1())
                    })),
            );
        }
        let steps = ordered(detail);
        let timeline = panel()
            .w(px(if window.viewport_size().width <= px(1200.) {
                288.
            } else {
                320.
            }))
            .flex_shrink_0()
            .child(
                panel_head()
                    .child(title("Workflow steps"))
                    .child(caption(steps.len().to_string())),
            )
            .child(
                col()
                    .p(px(8.))
                    .children(steps.iter().enumerate().map(|(i, node)| {
                        let id = node.id.clone();
                        let color = match node.status.as_str() {
                            "running" => 0xe2ba80,
                            "succeeded" => 0xb2b2b0,
                            _ => 0x9b9b99,
                        };
                        row()
                            .gap(px(10.))
                            .id(("step", i))
                            .focusable()
                            .tab_stop(true)
                            .cursor_pointer()
                            .px(px(8.))
                            .py(px(12.))
                            .rounded(px(6.))
                            .when(id == self.node, |el| {
                                el.bg(rgb(0x272727)).border_1().border_color(rgb(0x3e3e3c))
                            })
                            .hover(|el| el.bg(rgb(0x272727)))
                            .child(
                                row()
                                    .size(px(32.))
                                    .justify_center()
                                    .rounded_full()
                                    .bg(rgb(0x272727))
                                    .border_1()
                                    .border_color(rgb(0x3b3b39))
                                    .child(caption(format!("{:02}", i + 1)).text_color(rgb(color))),
                            )
                            .child(
                                col()
                                    .min_w_0()
                                    .flex_1()
                                    .gap(px(4.))
                                    .child(title(node.name.clone()).text_size(px(12.)).truncate())
                                    .child(caption(format!(
                                        "{} · {}",
                                        node.agent,
                                        duration(
                                            node.started_at.as_deref(),
                                            node.finished_at.as_deref()
                                        )
                                    ))),
                            )
                            .child(badge(&node.status).px(px(4.)).py_0())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(session) = this.history.detail.as_mut()
                                    && session.node != id
                                {
                                    session.select(id.clone());
                                    this.refresh_detail(cx);
                                    cx.notify();
                                }
                            }))
                    })),
            )
            .child(
                col()
                    .p(px(16.))
                    .gap(px(12.))
                    .border_t_1()
                    .border_color(rgb(0x313131))
                    .child(
                        row()
                            .justify_between()
                            .child(caption("Duration"))
                            .child(caption(duration(
                                run.started_at.as_deref(),
                                run.finished_at.as_deref(),
                            ))),
                    )
                    .child(
                        row()
                            .justify_between()
                            .child(caption("Author"))
                            .child(caption(run.actor.clone())),
                    )
                    .child(caption(format!("ID   {}", run.id))),
            );
        content
            .child(
                row()
                    .items_stretch()
                    .gap(px(24.))
                    .child(timeline)
                    .child(self.output(detail.nodes.iter().find(|n| n.id == self.node), cx)),
            )
            .into_any_element()
    }
}

fn toggle(
    key: (usize, usize, &'static str),
    label: &'static str,
    cx: &mut Context<Desktop>,
) -> Stateful<Div> {
    link(
        format!("log-{}-{}-{}", key.0, key.1, key.2),
        label,
        cx,
        move |this, _| {
            if let Some(session) = this.history.detail.as_mut() {
                if !session.expanded.remove(&key) {
                    session.expanded.insert(key);
                }
                session.scroll.remeasure_items(key.0..key.0 + 1);
            }
        },
    )
}
fn code(text: String) -> Div {
    caption(text)
        .font_family(if cfg!(target_os = "macos") {
            "Menlo"
        } else if cfg!(target_os = "windows") {
            "Consolas"
        } else {
            "monospace"
        })
        .line_height(px(20.))
        .text_color(rgb(0xc4c4c2))
}
impl Session {
    fn block(
        &self,
        text: &str,
        key: (usize, usize, &'static str),
        message: bool,
        cx: &mut Context<Desktop>,
    ) -> Div {
        let prefix = log::preview(text);
        let expanded = self.expanded.contains(&key);
        let content = if expanded { text } else { prefix }.to_owned();
        let body = if message {
            label(content).text_size(px(14.)).line_height(px(20.))
        } else {
            code(content)
        };
        col().child(body).when(prefix.len() != text.len(), |el| {
            el.when(!expanded, |el| el.child(caption("More content")))
                .child(row().child(toggle(
                    key,
                    if expanded { "Show less" } else { "Show more" },
                    cx,
                )))
        })
    }

    fn log_row(&self, i: usize, cx: &mut Context<Desktop>) -> Div {
        let Some(entry) = self.logs.entries.get(i) else {
            return div();
        };
        if self.raw {
            return code(self.logs.raw_line(i).to_owned()).min_h(px(20.));
        }
        let mut el = col().min_h(px(20.));
        if !entry.title.is_empty() {
            el = el
                .mb(px(12.))
                .child(title(entry.title.clone()).text_size(px(12.)));
        }
        el = el.children(entry.metadata.iter().cloned().map(caption));
        for (j, block) in entry.blocks.iter().enumerate() {
            if !block.label.is_empty() {
                el = el.child(title(block.label).text_size(px(12.)));
            }
            el = el.child(self.block(&block.text, (i, j, "text"), block.message, cx));
            if let Some((status, details)) = &block.report {
                let key = (i, j, "open");
                el = el
                    .child(caption(format!("Reported status: {status}")))
                    .child(row().child(toggle(key, "Result details", cx)));
                if self.expanded.contains(&key) {
                    el = el.child(self.block(details, (i, j, "report"), false, cx));
                }
            }
        }
        el
    }
    fn output(&self, node: Option<&NodeRun>, cx: &mut Context<Desktop>) -> Div {
        let mut output = panel()
            .min_w_0()
            .flex_1()
            .min_h(px(560.))
            .child(
                panel_head()
                    .child(
                        row()
                            .min_w_0()
                            .flex_1()
                            .gap(px(12.))
                            .child(icon("terminal", 18., 0xd1d1cf))
                            .child(
                                title(node.map_or("Session", |n| &n.name).to_string()).truncate(),
                            ),
                    )
                    .child(link(
                        "follow-log",
                        if self.follow {
                            "☑   Follow logs"
                        } else {
                            "☐   Follow logs"
                        },
                        cx,
                        |this, _| {
                            if let Some(session) = this.history.detail.as_mut() {
                                session.follow = !session.follow;
                            }
                        },
                    )),
            )
            .child(
                footer()
                    .gap(px(16.))
                    .child(caption("Session output").flex_shrink_0())
                    .child(
                        caption(
                            node.and_then(|n| n.session_id.clone())
                                .unwrap_or_else(|| "No session started".into()),
                        )
                        .min_w_0()
                        .truncate(),
                    ),
            );
        if let Some(error) = node.and_then(|n| n.error.clone()) {
            output = output.child(warning(error));
        }
        let toolbar = row()
            .gap(px(8.))
            .py(px(12.))
            .px(px(24.))
            .flex_wrap()
            .children([(false, "Readable"), (true, "Raw")].map(|(raw, name)| {
                button(name, name, false, cx, move |this, _, _| {
                    if let Some(session) = this.history.detail.as_mut() {
                        session.raw = raw;
                        session.scroll.remeasure();
                    }
                })
                .when(raw == self.raw, |el| el.border_color(rgb(0xa6a6a4)))
            }))
            .child(
                link("copy-log", "Copy", cx, |this, cx| {
                    if let Some(session) = &this.history.detail {
                        cx.write_to_clipboard(ClipboardItem::new_string(session.logs.raw.clone()));
                    }
                })
                .child(icon("copy", 14., 0xaeaeac)),
            );
        let viewport = div()
            .bg(rgb(0x181818))
            .p(px(24.))
            .h(px(420.))
            .flex_shrink_0()
            .text_color(rgb(0xc4c4c2));
        let viewport = if self.logs.raw.is_empty() {
            viewport.child(code("Waiting for agent output…".into()))
        } else {
            // Build only the visible rows, even for long CLI sessions.
            viewport.child(
                list(
                    self.scroll.clone(),
                    cx.processor(|this, index, _, cx| {
                        let Some(session) = this.history.detail.as_ref() else {
                            return div().into_any_element();
                        };
                        session.log_row(index, cx).into_any_element()
                    }),
                )
                .size_full(),
            )
        };
        output = output.child(toolbar).child(viewport);
        if let Some(result) = node.and_then(|n| n.result.as_ref()) {
            output = output.child(row().p(px(16.)).child(link(
                "step-result",
                if self.show_result {
                    "▾  Step result"
                } else {
                    "▸  Step result"
                },
                cx,
                |this, _| {
                    if let Some(session) = this.history.detail.as_mut() {
                        session.show_result = !session.show_result;
                    }
                },
            )));
            if self.show_result {
                output = output.child(
                    div()
                        .id("step-result-text")
                        .overflow_x_scroll()
                        .p(px(16.))
                        .child(code(format!("{result:#}"))),
                );
            }
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use super::{duration, ordered};
    use factory_core::{RunDetail, TriggerEvent};
    use serde_json::json;

    fn fixture() -> RunDetail {
        let event = TriggerEvent::issue("example/test", 8, "Fixture", "developer", "");
        let mut run = json!(event);
        run["id"] = json!("fixture");
        run["attempt"] = json!(1);
        run["created_at"] = json!("2026-01-01T00:00:00Z");
        run["status"] = json!("running");
        let node = |id: &str| json!({"id":id,"name":id,"agent":"codex","status":"pending","access":"read","prompt":"prompt"});
        let mut end = node("end");
        end["depends_on"] = json!(["left", "right", "right"]);
        serde_json::from_value(json!({
            "event":event, "run":run,
            "flow":{"id":"new_issue","name":"Fixture","enabled":true,"nodes":[end,node("left"),node("right")]},
            "nodes":[node("right"),node("end"),node("left")]
        })).unwrap()
    }
    #[test]
    fn step_order_obeys_dependencies_and_definition_order() {
        let detail = fixture();
        let ids = ordered(&detail)
            .iter()
            .map(|n| n.id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(ids, ["left", "right", "end"]);
        assert_eq!(detail.nodes[0].id, "right");
    }

    #[test]
    fn cyclic_or_missing_dependencies_preserve_original_order() {
        for dependency in ["end", "missing"] {
            let mut detail = fixture();
            detail.flow.nodes[1].depends_on.push(dependency.into());
            let ids = ordered(&detail)
                .iter()
                .map(|n| n.id.as_str())
                .collect::<Vec<_>>();
            assert_eq!(ids, ["right", "end", "left"]);
        }
    }

    #[test]
    fn duration_handles_queued_and_finished_nodes() {
        assert_eq!(duration(None, None), "—");
        assert_eq!(
            duration(Some("2026-01-01T00:00:00Z"), Some("2026-01-01T00:01:02Z")),
            "1m 2s"
        );
    }
}
