use super::*;
use factory_core::{AgentConfig, AgentModel, Flow, FlowNode};
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
mod graph;
mod inspector;
mod layout;

#[derive(Default)]
pub(super) struct FlowState {
    #[cfg(all(feature = "visual-tests", debug_assertions, target_os = "macos"))]
    fixture: bool,
    trigger: usize,
    selected: Option<usize>,
    edge: Option<(usize, usize)>,
    schemas: HashMap<String, String>,
    menu: Option<String>,
    catalogs: HashMap<String, inspector::Catalog>,
    view: Option<graph::View>,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    focus: Option<FocusHandle>,
    drag: Option<graph::Drag>,
}

fn profiles(settings: &Value, trigger: &str) -> Vec<(String, String, bool)> {
    let Some(sources) = settings["source_connectors"].as_array() else {
        return vec![];
    };
    sources
        .iter()
        .filter(|s| source_supports(s, trigger))
        .map(|s| {
            (
                s["id"].as_str().unwrap_or_default().to_owned(),
                source_label(s, sources),
                s["has_token"] == true,
            )
        })
        .collect()
}

fn check(
    id: String,
    title: &'static str,
    checked: bool,
    cx: &mut Context<Desktop>,
    change: impl Fn(&mut Flow) + 'static,
) -> impl IntoElement {
    row()
        .id(SharedString::from(id))
        .tab_index(0)
        .gap_2()
        .cursor_pointer()
        .child(
            row()
                .justify_center()
                .size(px(12.))
                .rounded(px(3.))
                .border_1()
                .border_color(rgb(if checked { 0xe76a30 } else { 0x797977 }))
                .when(checked, |d| {
                    d.bg(rgb(0xe76a30)).child(icon("check", 11., 0x181818))
                }),
        )
        .child(
            label(title)
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(rgb(0x9db587)),
        )
        .on_click(cx.listener(move |s, _, _, cx| s.edit_flow(cx, |flow| change(flow))))
}

impl Desktop {
    fn current_flow(&self) -> Option<(usize, Flow)> {
        let (index, raw) = self.settings["flows"]
            .as_array()?
            .iter()
            .enumerate()
            .find(|(_, f)| f["id"] == TRIGGERS[self.flow.trigger].0)?;
        let mut flow: Flow = serde_json::from_value(raw.clone()).ok()?;
        layout::display(&mut flow);
        Some((index, flow))
    }
    fn edit_flow(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Flow)) {
        if self.busy {
            return;
        }
        if let Some((index, mut flow)) = self.current_flow() {
            change(&mut flow);
            self.settings["flows"][index] = json!(flow);
            self.notice.clear();
            self.dirty = true;
            cx.notify();
        }
    }
    fn change_graph(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Flow) -> Result<(), &'static str>,
    ) {
        if self.busy {
            return;
        }
        if let Some((index, mut flow)) = self.current_flow() {
            let auto = layout::automatic(&flow);
            match change(&mut flow).and_then(|_| {
                if auto {
                    layout::arrange(&mut flow)
                } else {
                    Ok(())
                }
            }) {
                Ok(()) => {
                    self.settings["flows"][index] = json!(flow);
                    self.dirty = true;
                    self.notice.clear();
                    self.flow.edge = None;
                    if auto {
                        self.flow.view = None;
                    }
                }
                Err(message) => self.notice = message.to_owned(),
            }
            cx.notify();
        }
    }
    fn add_step(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.change_graph(cx, |flow| {
            let id = format!("step_{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
            flow.nodes.push(FlowNode {
                name: "New step".into(),
                id,
                agent: "codex".into(),
                model: String::new(),
                effort: String::new(),
                access: "write".into(),
                prompt: String::new(),
                result_schema: json!({"type":"object"}),
                depends_on: vec![],
                token_overrides: Default::default(),
                codex_account_id: None,
                position: factory_core::Position {
                    x: 80. + flow.nodes.len() as f64 * 280.,
                    y: 180.,
                },
            });
            Ok(())
        });
        self.flow.selected = self
            .current_flow()
            .and_then(|(_, f)| f.nodes.len().checked_sub(1));
        self.flow.view = None;
        self.flow.menu = None;
    }
    fn remove_selection(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.flow.drag = None;
        if let Some(index) = self.flow.selected.take() {
            self.change_graph(cx, |f| {
                if index >= f.nodes.len() {
                    return Err("Missing step.");
                }
                layout::remove(f, index);
                Ok(())
            });
        } else if let Some((a, b)) = self.flow.edge.take() {
            self.change_graph(cx, |f| {
                let id = f.nodes[a].id.clone();
                f.nodes[b].depends_on.retain(|d| d != &id);
                Ok(())
            });
        }
        self.flow.menu = None;
    }
    fn save_workflow(&mut self, cx: &mut Context<Self>) {
        if self.busy || !self.dirty {
            return;
        }
        let Some((_, f)) = self.current_flow() else {
            return;
        };
        for (i, n) in f.nodes.iter().enumerate() {
            if let Some(raw) = self.flow.schemas.get(&n.id)
                && let Err(e) = serde_json::from_str::<Value>(raw)
            {
                self.flow.selected = Some(i);
                self.notice = format!("The result schema needs valid JSON before saving. {e}");
                cx.notify();
                return;
            }
        }
        if let Err(e) = f.validate() {
            self.notice = format!("Could not update workflow. {e}");
            cx.notify();
            return;
        }
        self.save(cx);
    }
    fn activation(&self, f: &Flow, cx: &mut Context<Self>) -> Div {
        let sources = profiles(&self.settings, &f.id);
        let paragraph = |text: &'static str| muted(text).line_height(px(16.)).mb(px(16.));
        let explanation = "Changes take effect after saving. Applies to new runs and retries. Queued and running tasks continue. Use Cancel to stop an existing task.";
        let empty = if matches!(f.id.as_str(), "release" | "pr_approved") {
            "Add a GitHub Issues connector in Sources. The global workflow control remains available."
        } else {
            "Add a source connector in Sources. The global workflow control remains available."
        };
        let mut controls = panel()
            .rounded(px(8.))
            .p(px(24.))
            .pb(px(27.))
            .flex_none()
            .child(check(
                "global-activation".into(),
                "Enable workflow globally",
                f.enabled,
                cx,
                |f| f.enabled = !f.enabled,
            ))
            .child(
                label("Source connectors")
                    .line_height(px(24.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(16.)),
            )
            .child(paragraph(explanation))
            .when(sources.is_empty(), |d| d.child(paragraph(empty)));
        for (id, title, token) in &sources {
            let allowed = f.profile_activation.get(id).copied().unwrap_or(true);
            let id = id.clone();
            controls = controls.child(
                panel()
                    .p_3()
                    .gap_3()
                    .child(label(title.clone()))
                    .child(check(
                        format!("activate-{id}"),
                        "Allow new runs for this account",
                        allowed,
                        cx,
                        move |f| {
                            f.profile_activation.insert(id.clone(), !allowed);
                        },
                    ))
                    .child(muted(if !f.enabled {
                        "Disabled globally"
                    } else if allowed {
                        "Enabled"
                    } else {
                        "Disabled for this account"
                    }))
                    .when(!*token, |d| {
                        d.child(muted(
                            "No token saved. Activation does not confirm a working connection.",
                        ))
                    }),
            );
        }
        for id in f.profile_activation.keys().filter(|id| {
            !self.settings["source_connectors"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|s| s["id"].as_str() == Some(id.as_str()))
        }) {
            let id = id.clone();
            controls = controls.child(
                panel()
                    .p_3()
                    .gap_2()
                    .child(label(format!("Unavailable source: {id}")))
                    .child(muted(
                        "This preference has no effect while this source is unavailable.",
                    ))
                    .child(button(
                        format!("remove-pref-{id}"),
                        "Remove preference",
                        false,
                        cx,
                        move |s, _, cx| {
                            s.edit_flow(cx, |f| {
                                f.profile_activation.remove(&id);
                            })
                        },
                    )),
            );
        }
        controls.child(paragraph("Reactivating discovers work that is still eligible. Events no longer observable at the source are not replayed."))
    }
    pub(super) fn workflows(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some((_, flow)) = self.current_flow() else {
            return muted("Workflow unavailable.").into_any_element();
        };
        let mut tabs = row()
            .gap(px(12.))
            .p(px(8.))
            .w_full()
            .mt(px(32.))
            .mb(px(24.))
            .flex_none();
        for (i, (id, title, _, _)) in TRIGGERS.iter().copied().enumerate() {
            let active = i == self.flow.trigger;
            let count = self.settings["flows"]
                .as_array()
                .and_then(|list| list.iter().find(|f| f["id"] == id))
                .and_then(|f| f["nodes"].as_array())
                .map_or(0, Vec::len);
            let fg = if active { 0xedb184 } else { 0xd1d1cf };
            let sub = if active { 0xbc906d } else { 0x939391 };
            tabs = tabs.child(
                row()
                    .id(("trigger", i))
                    .flex_basis(px([157., 177., 207., 151.][i]))
                    .tab_index(0)
                    .flex_grow(1.)
                    .gap(px(12.))
                    .h(px(74.))
                    .p(px(16.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .border_1()
                    .border_color(rgb(if active { 0xa96e44 } else { 0x313131 }))
                    .bg(rgb(if active { 0x272727 } else { 0x1f1f1f }))
                    .child(muted(format!("{:02}", i + 1)).text_color(rgb(sub)))
                    .child(
                        col()
                            .flex_grow(1.)
                            .gap_1()
                            .child(
                                label(title)
                                    .text_size(px(12.))
                                    .line_height(px(20.))
                                    .text_color(rgb(fg)),
                            )
                            .child(
                                muted(format!("{count} step{}", if count == 1 { "" } else { "s" }))
                                    .text_color(rgb(sub)),
                            ),
                    )
                    .child(icon("git-branch", 18., if active { fg } else { 0x9db587 }))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if s.busy || s.flow.trigger == i {
                            return;
                        }
                        if s.dirty {
                            s.notice =
                                "Save or discard your changes before switching triggers.".into();
                        } else {
                            s.flow = FlowState {
                                trigger: i,
                                ..Default::default()
                            };
                            s.clear_inputs();
                            s.notice.clear();
                        }
                        cx.notify();
                    })),
            );
        }
        let (_, _, short, description) = TRIGGERS[self.flow.trigger];
        let count = flow.nodes.len();
        let edges: usize = flow.nodes.iter().map(|n| n.depends_on.len()).sum();
        let height = if window.viewport_size().width >= px(1600.) {
            640.
        } else {
            560.
        };
        let toolbar = row()
            .h(px(64.))
            .px(px(16.))
            .gap_2()
            .border_b_1()
            .border_color(rgb(0x313131))
            .child(div().rounded_full().size(px(7.)).bg(rgb(0x87b18b)))
            .child(muted(short).text_color(rgb(0xb7b7b5)))
            .child(
                muted(format!(
                    "{count} node{} · {edges} connection{}",
                    if count == 1 { "" } else { "s" },
                    if edges == 1 { "" } else { "s" }
                ))
                .flex_1()
                .ml_3(),
            )
            .child(
                button("arrange", "Arrange flow", false, cx, move |s, _, cx| {
                    if count == 0 || s.busy {
                        return;
                    }
                    s.change_graph(cx, layout::arrange);
                    s.flow.view = None;
                })
                .w(px(123.))
                .text_size(px(12.))
                .h(px(38.))
                .px(px(10.))
                .when(count == 0, |d| d.opacity(0.45))
                .child(icon("git-branch", 16., 0xb7b7b5))
                .flex_row_reverse(),
            )
            .child(
                button("add-step", "Add step", false, cx, |s, _, cx| s.add_step(cx))
                    .w(px(102.))
                    .text_size(px(12.))
                    .h(px(38.))
                    .px(px(10.))
                    .child(icon("plus", 16., 0xb7b7b5))
                    .flex_row_reverse(),
            );
        let mut body = row()
            .h(px(height))
            .w_full()
            .child(self.canvas_view(&flow, cx));
        if let Some(n) = self.flow.selected.and_then(|i| flow.nodes.get(i)) {
            body = body.child(self.inspector(n, window, cx));
        }
        let footer = row()
            .p_4()
            .gap_4()
            .border_t_1()
            .border_color(rgb(0x313131))
            .child(muted(description).flex_1())
            .child(label("Parallel steps"))
            .child(div().w(px(70.)).child(self.input(
                format!("parallel-{}", flow.id),
                flow.max_parallel.to_string(),
                "3",
                false,
                false,
                window,
                cx,
                |s, v, cx| s.edit_flow(cx, |f| f.max_parallel = v.parse().unwrap_or(0)),
            )));
        let actions = row()
            .gap_3()
            .when(self.dirty, |d| {
                d.child(button(
                    "discard-workflow",
                    "Discard",
                    false,
                    cx,
                    |s, _, cx| {
                        if !s.busy {
                            let trigger = s.flow.trigger;
                            s.discard(cx);
                            s.flow.trigger = trigger;
                        }
                    },
                ))
            })
            .child(
                button(
                    "save-workflow",
                    if self.busy {
                        "Saving…"
                    } else {
                        "Save workflow"
                    },
                    true,
                    cx,
                    |s, _, cx| s.save_workflow(cx),
                )
                .flex_row_reverse()
                .w(px(150.))
                .h(px(38.))
                .px(px(10.))
                .child(icon("floppy-disk", 17., 0xffffff))
                .when(self.busy || !self.dirty, |d| d.opacity(0.45)),
            );
        col()
            .w_full()
            .flex_none()
            .child(
                row()
                    .justify_between()
                    .child(
                        col()
                            .gap(px(8.))
                            .child(
                                muted("DESIGN YOUR PRODUCTION LINE")
                                    .line_height(px(16.))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(heading("Workflows").text_size(px(30.)).line_height(px(36.)))
                            .child(
                                muted("Four entry points. Your way of building.")
                                    .text_size(px(14.))
                                    .line_height(px(20.)),
                            ),
                    )
                    .child(actions),
            )
            .child(tabs)
            .child(self.activation(&flow, cx))
            .child(
                panel()
                    .rounded(px(8.))
                    .flex_none()
                    .child(toolbar)
                    .child(body)
                    .child(footer),
            )
            .into_any_element()
    }
}

#[cfg(all(feature = "visual-tests", debug_assertions, target_os = "macos"))]
impl Desktop {
    pub(crate) fn workflow_smoke(&mut self, cx: &mut Context<Self>) {
        assert!(self.page == Page::Workflows && !self.dirty && !self.busy);
        let original = self.settings.clone();
        let (_, initial) = self.current_flow().expect("initial workflow");
        let count = initial.nodes.len();
        assert!(count > 0);
        self.add_step(cx);
        assert!(self.dirty && self.flow.selected == Some(count));
        self.change_graph(cx, |f| layout::connect(f, 0, count));
        let (_, connected) = self.current_flow().unwrap();
        assert_eq!(
            connected.nodes[count].depends_on,
            [initial.nodes[0].id.clone()]
        );
        self.flow.selected = None;
        self.flow.edge = Some((0, count));
        self.remove_selection(cx);
        assert!(
            self.current_flow().unwrap().1.nodes[count]
                .depends_on
                .is_empty()
        );
        self.flow.selected = Some(count);
        self.remove_selection(cx);
        assert_eq!(self.current_flow().unwrap().1.nodes.len(), count);
        self.discard(cx);
        assert_eq!(self.settings, original);
        self.flow.selected = Some(0);
        // Keep the visual fixture independent of any installed CLI or live account.
        self.flow.fixture = true;
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::profiles;
    use serde_json::json;

    #[test]
    fn workflow_profiles_follow_source_capabilities_and_disambiguate_accounts() {
        let scope = json!({"project_id":"11111111-1111-4111-8111-111111111111","repository_id":"22222222-2222-4222-8222-222222222222"});
        let account = "33333333-3333-4333-8333-333333333333";
        let azure = json!({"id":"azure","type":"azure_devops","account":account,"label":"Team","has_token":true,"azure_devops":{"organization":"contoso","repositories":[scope]}});
        let mut boards = azure.clone();
        boards["id"] = json!("boards");
        boards["azure_devops"]["boards"] = json!([scope]);
        let settings = json!({"source_connectors":[{"id":"gh","type":"github_issues","label":"Team","account":"dev","has_token":false},azure,boards]});
        let github = ("gh".to_owned(), "Team (@dev)".to_owned(), false);
        for trigger in ["pr_approved", "release"] {
            assert_eq!(profiles(&settings, trigger), vec![github.clone()]);
        }
        let board = (
            "boards".to_owned(),
            format!("Team (contoso · {account}) (boards)"),
            true,
        );
        assert_eq!(
            profiles(&settings, "new_issue"),
            vec![github.clone(), board.clone()]
        );
        assert_eq!(
            profiles(&settings, "pr_review"),
            vec![
                github,
                (
                    "azure".to_owned(),
                    format!("Team (contoso · {account}) (azure)"),
                    true
                ),
                board
            ]
        );
    }
}
