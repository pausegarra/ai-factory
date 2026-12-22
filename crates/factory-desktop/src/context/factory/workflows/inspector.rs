use super::*;

pub(super) struct Catalog {
    request: uuid::Uuid,
    result: Option<Result<Vec<AgentModel>, String>>,
}

pub(super) fn agent_name(id: &str) -> &'static str {
    match id {
        "codex" => "Codex",
        "opencode" => "OpenCode",
        "antigravity" => "Antigravity",
        _ => "Unknown",
    }
}

fn field(title: impl Into<SharedString>, control: impl IntoElement) -> Div {
    col()
        .flex_none()
        .gap_2()
        .child(
            label(title)
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM),
        )
        .child(control)
}

fn set_agent(n: &mut FlowNode, source: Option<&str>, key: &str, value: String) {
    if let Some(id) = source {
        if key == "agent" && value.is_empty() {
            n.token_overrides.remove(id);
            return;
        }
        let cfg = n
            .token_overrides
            .entry(id.to_owned())
            .or_insert_with(|| AgentConfig {
                agent: value.clone(),
                model: String::new(),
                effort: String::new(),
            });
        update_config(&mut cfg.agent, &mut cfg.model, &mut cfg.effort, key, value);
    } else {
        update_config(&mut n.agent, &mut n.model, &mut n.effort, key, value);
    }
}

fn update_config(
    agent: &mut String,
    model: &mut String,
    effort: &mut String,
    key: &str,
    value: String,
) {
    match key {
        "agent" => {
            *agent = value;
            model.clear();
            effort.clear();
        }
        "model" => {
            *model = value;
            effort.clear();
        }
        "effort" => *effort = value,
        _ => {}
    }
}

impl Desktop {
    fn edit_step(&mut self, cx: &mut Context<Self>, patch: impl FnOnce(&mut FlowNode)) {
        if let Some(i) = self.flow.selected {
            self.edit_flow(cx, |f| {
                if let Some(n) = f.nodes.get_mut(i) {
                    patch(n);
                }
            });
        }
    }

    fn choice(
        &self,
        id: String,
        current: &str,
        options: Vec<(String, String)>,
        enabled: bool,
        cx: &mut Context<Self>,
        change: impl Fn(&mut FlowNode, String) + 'static,
    ) -> Div {
        let enabled = enabled && !self.busy;
        let open = enabled && self.flow.menu.as_ref() == Some(&id);
        let title = options
            .iter()
            .find(|(key, _)| key == current)
            .map(|(_, label)| label.clone())
            .unwrap_or_else(|| format!("{current} (not available)"));
        let key = id.clone();
        let mut picker = col().gap_1().child(
            row()
                .id(SharedString::from(id.clone()))
                .when(enabled, |d| d.tab_index(0).cursor_pointer())
                .when(!enabled, |d| d.opacity(0.45))
                .border_1()
                .border_color(rgb(if open { 0xe76a30 } else { 0x3c3c3a }))
                .bg(rgb(0x272727))
                .rounded(px(6.))
                .h(px(36.))
                .px_3()
                .child(label(title).truncate().flex_1().text_size(px(13.)))
                .child(icon("caret-down", 14., 0x929290))
                .on_click(cx.listener(move |s, _, _, cx| {
                    if !enabled {
                        return;
                    }
                    s.flow.menu = if open { None } else { Some(key.clone()) };
                    cx.notify();
                })),
        );
        if open {
            let change = Rc::new(change);
            let mut list = panel()
                .id(SharedString::from(format!("{id}-options")))
                .max_h(px(180.))
                .overflow_y_scroll();
            for (i, (value, title)) in options.into_iter().enumerate() {
                let change = change.clone();
                list = list.child(
                    label(title)
                        .id(SharedString::from(format!("{id}-option-{i}")))
                        .tab_index(0)
                        .cursor_pointer()
                        .flex_none()
                        .text_size(px(13.))
                        .p_2()
                        .when(value == current, |d| d.text_color(rgb(0xedb184)))
                        .hover(|d| d.bg(rgb(0x363636)))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.flow.menu = None;
                            s.edit_step(cx, |n| change(n, value.clone()));
                        })),
                );
            }
            picker = picker.child(list);
        }
        picker
    }
    fn agent_block(
        &mut self,
        n: &FlowNode,
        profile: Option<(&str, &str)>,
        cx: &mut Context<Self>,
    ) -> Div {
        let source = profile.map(|(id, _)| id.to_owned());
        let mut options = vec![];
        let (agent, model, effort) = if let Some((id, _)) = profile {
            options.push((String::new(), "Use step defaults".to_string()));
            n.token_overrides
                .get(id)
                .map(|cfg| (cfg.agent.as_str(), cfg.model.as_str(), cfg.effort.as_str()))
                .unwrap_or(("", "", ""))
        } else {
            (n.agent.as_str(), n.model.as_str(), n.effort.as_str())
        };
        for id in ["codex", "opencode", "antigravity"] {
            options.push((id.to_string(), agent_name(id).to_string()));
        }
        let prefix = format!("step-{}-{:?}", n.id, source);
        let target = source.clone();
        let mut block = col().flex_none().gap_3().child(field(
            profile
                .map(|(_, title)| format!("Agent for {title}"))
                .unwrap_or_else(|| "Agent".to_string()),
            self.choice(
                format!("{prefix}-agent"),
                agent,
                options,
                true,
                cx,
                move |n, v| set_agent(n, target.as_deref(), "agent", v),
            ),
        ));
        if agent.is_empty() {
            return block;
        }
        let key = json!([
            agent,
            source,
            self.settings["commands"][agent],
            self.settings["codex_bindings"]
        ])
        .to_string();
        #[cfg(all(feature = "visual-tests", debug_assertions, target_os = "macos"))]
        if self.flow.fixture {
            self.flow
                .catalogs
                .entry(key.clone())
                .or_insert_with(|| Catalog {
                    request: uuid::Uuid::nil(),
                    result: Some(Ok(vec![])),
                });
        }
        if !self.flow.catalogs.contains_key(&key) {
            let request = uuid::Uuid::new_v4();
            self.flow.catalogs.insert(
                key.clone(),
                Catalog {
                    request,
                    result: None,
                },
            );
            let factory = self.factory.clone();
            let id = source.clone();
            let name = agent.to_string();
            let key = key.clone();
            self.task(
                cx,
                async move { factory.agent_models_for_source(&name, id.as_deref()).await },
                move |s, result, _| {
                    if let Some(slot) = s.flow.catalogs.get_mut(&key)
                        && slot.request == request
                    {
                        slot.result = Some(result.map_err(|e| e.to_string()));
                    }
                },
            );
        }
        let name = agent_name(agent);
        let (models, status, retry): (&[AgentModel], String, bool) =
            match &self.flow.catalogs[&key].result {
                None => (&[], format!("Loading {name} models…"), false),
                Some(Err(e)) => (&[], format!("Could not load {name} models. {e}"), true),
                Some(Ok(list)) => (
                    list,
                    if list.is_empty() {
                        format!("No models available. Check {name} provider configuration.")
                    } else {
                        format!("{} models from {name}.", list.len())
                    },
                    false,
                ),
            };
        let mut model_options = vec![(String::new(), "CLI default".to_owned())];
        let mut effort_options = vec![(String::new(), "Default".to_owned())];
        for m in models {
            model_options.push((
                m.id.clone(),
                if agent == "opencode" {
                    format!("{} ({})", m.name, m.id)
                } else {
                    m.name.clone()
                },
            ));
            if m.id == model {
                effort_options.extend(m.efforts.iter().cloned().map(|e| (e.clone(), e)));
            }
        }
        let target = source.clone();
        let loaded = self.flow.catalogs[&key].result.is_some();
        let has_effort = effort_options.len() > 1;
        block = block
            .child(field(
                "Model",
                self.choice(
                    format!("{prefix}-model"),
                    model,
                    model_options,
                    loaded,
                    cx,
                    move |n, v| set_agent(n, target.as_deref(), "model", v),
                ),
            ))
            .child(muted("CLI default uses the agent's configured model."))
            .child(
                row()
                    .gap_2()
                    .child(muted(status).flex_1())
                    .when(loaded, |d| {
                        d.child(button(
                            format!("{prefix}-refresh"),
                            if retry { "Retry" } else { "Refresh" },
                            false,
                            cx,
                            move |s, _, cx| {
                                s.flow.catalogs.remove(&key);
                                cx.notify();
                            },
                        ))
                    }),
            )
            .child(field(
                "Effort",
                self.choice(
                    format!("{prefix}-effort"),
                    effort,
                    effort_options,
                    loaded && !model.is_empty() && (has_effort || !effort.is_empty()),
                    cx,
                    move |n, v| set_agent(n, source.as_deref(), "effort", v),
                ),
            ))
            .child(muted(if model.is_empty() {
                "Select a model to choose effort."
            } else if !has_effort {
                "This model uses its default effort."
            } else if agent == "opencode" {
                "Variants supported by this OpenCode model."
            } else {
                "Reasoning efforts supported by this model."
            }));
        block
    }

    pub(super) fn inspector(
        &mut self,
        n: &FlowNode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let sources = profiles(&self.settings, TRIGGERS[self.flow.trigger].0);
        let key = format!("{}-{}", TRIGGERS[self.flow.trigger].0, n.id);
        let name = self.input(
            format!("{key}-name"),
            n.name.clone(),
            "",
            false,
            false,
            window,
            cx,
            |s, v, cx| s.edit_step(cx, |n| n.name = v),
        );
        let prompt = self.input(
            format!("{key}-prompt"),
            n.prompt.clone(),
            "Describe what this step should do…",
            true,
            false,
            window,
            cx,
            |s, v, cx| s.edit_step(cx, |n| n.prompt = v),
        );
        let schema_text =
            self.flow.schemas.get(&n.id).cloned().unwrap_or_else(|| {
                serde_json::to_string_pretty(&n.result_schema).unwrap_or_default()
            });
        let error = serde_json::from_str::<Value>(&schema_text).err();
        let id = n.id.clone();
        let schema = self.input(
            format!("{key}-schema"),
            schema_text,
            "",
            true,
            false,
            window,
            cx,
            move |s, v, cx| {
                let parsed = serde_json::from_str(&v);
                s.flow.schemas.insert(id.clone(), v);
                s.edit_step(cx, |n| {
                    if let Ok(value) = parsed {
                        n.result_schema = value
                    }
                });
            },
        );
        let mut content=col().p_4().gap_4().child(field("Name",name)).child(self.agent_block(n,None,cx))
            .child(label("Source token overrides").text_size(px(13.)).font_weight(FontWeight::SEMIBOLD))
            .child(muted("Optional for this step. Each token uses the step defaults unless you choose an agent below."))
            .when(sources.is_empty(),|d|d.child(muted("Add a source connector in Sources to choose a different configuration for this step.")));
        for (id, title, _) in &sources {
            content = content.child(
                panel()
                    .flex_none()
                    .p_3()
                    .gap_2()
                    .child(label(title.clone()))
                    .child(self.agent_block(n, Some((id, title)), cx)),
            );
        }
        for id in n
            .token_overrides
            .keys()
            .filter(|id| !sources.iter().any(|s| &s.0 == *id))
        {
            let id = id.clone();
            content = content.child(
                panel()
                    .flex_none()
                    .p_3()
                    .gap_2()
                    .child(label(format!("Unavailable source: {id}")))
                    .child(muted(
                        "This override is inactive because its token source is unavailable for this workflow.",
                    ))
                    .child(button(
                        format!("remove-override-{id}"),
                        "Remove override",
                        false,
                        cx,
                        move |s, _, cx| {
                            s.edit_step(cx, |n| {
                                n.token_overrides.remove(&id);
                            })
                        },
                    )),
            );
        }
        content = content
            .child(field(
                "Workspace access",
                self.choice(
                    "access".to_string(),
                    &n.access,
                    vec![
                        ("read".into(), "Read only".into()),
                        ("write".into(), "Read and write".into()),
                    ],
                    true,
                    cx,
                    |n, v| n.access = v,
                ),
            ))
            .child(field("Prompt", prompt))
            .child(muted(
                "The agent also receives the event, workspace and previous results.",
            ))
            .child(field("Result schema · JSON", schema))
            .when_some(error, |d, e| {
                d.child(
                    muted(format!(
                        "The result schema needs valid JSON before saving. {e}"
                    ))
                    .text_color(rgb(0xe1917a)),
                )
            })
            .child(
                row()
                    .gap_2()
                    .child(icon("code", 14., 0x929290))
                    .child(muted(n.id.clone())),
            )
            .child(
                button("delete-step", "Delete step", false, cx, |s, _, cx| {
                    s.remove_selection(cx)
                })
                .text_color(rgb(0xe1917a))
                .flex_row_reverse()
                .child(icon("trash", 16., 0xe1917a)),
            );
        col()
            .h_full()
            .flex_none()
            .w(px(if window.viewport_size().width <= px(1200.) {
                304.
            } else {
                336.
            }))
            .border_l_1()
            .border_color(rgb(0x3c3c3a))
            .child(
                row()
                    .justify_between()
                    .p_3()
                    .border_b_1()
                    .border_color(rgb(0x313131))
                    .child(muted("STEP SETTINGS"))
                    .child(
                        row()
                            .id("close-inspector")
                            .cursor_pointer()
                            .child(icon("x", 18., 0x929290))
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.flow.selected = None;
                                s.flow.menu = None;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .id(SharedString::from(format!("inspector-{key}")))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(content),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::{FlowNode, json, set_agent};
    #[test]
    fn changing_agent_resets_only_the_selected_profile() {
        let mut n:FlowNode=serde_json::from_value(json!({"id":"build","name":"Builder","agent":"codex","model":"a","effort":"high","access":"write","prompt":"Build"})).unwrap();
        set_agent(&mut n, Some("profile"), "agent", "opencode".into());
        set_agent(&mut n, Some("profile"), "model", "b".into());
        set_agent(&mut n, Some("profile"), "agent", "antigravity".into());
        assert_eq!(n.model, "a");
        assert_eq!(n.effort, "high");
        assert!(n.token_overrides["profile"].model.is_empty());
        set_agent(&mut n, Some("profile"), "agent", String::new());
        assert!(n.token_overrides.is_empty());
        set_agent(&mut n, None, "model", "c".into());
        assert!(n.effort.is_empty());
    }
}
