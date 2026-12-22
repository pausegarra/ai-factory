use super::*;

fn needs_attention(runs: &[Value]) -> usize {
    let order = |r: &Value| {
        (
            DateTime::parse_from_rfc3339(string(&r["created_at"])).ok(),
            count(&r["attempt"]),
            string(&r["id"]).to_owned(),
        )
    };
    let mut latest = HashMap::<String, &Value>::new();
    for run in runs {
        if matches!(string(&run["status"]), "queued" | "running" | "cancelled") {
            continue;
        }
        let key = if run["trigger_id"] == "pr_approved" {
            format!(
                "approval:{}#{}",
                string(&run["repository"]).to_lowercase(),
                run["number"]
            )
        } else {
            format!("event:{}", string(&run["event_id"]))
        };
        if latest.get(&key).is_none_or(|old| order(old) < order(run)) {
            latest.insert(key, run);
        }
    }
    latest
        .values()
        .filter(|r| r["status"] != "succeeded")
        .count()
}

fn capacity(data: &Value, width: f32, cx: &mut Context<Desktop>) -> Div {
    let used = count(&data["global"]["active"]);
    let limit = count(&data["global"]["limit"]);
    panel()
        .rounded(px(8.))
        .w(px(width))
        .flex_shrink_0()
        .p(px(24.))
        .child(
            row()
                .justify_between()
                .child(title("Capacity"))
                .child(eyebrow("GLOBAL")),
        )
        .child(
            row()
                .items_end()
                .gap(px(8.))
                .mt(px(24.))
                .mb(px(16.))
                .child(
                    div()
                        .text_size(px(48.))
                        .line_height(px(48.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(0xececea))
                        .child(used.to_string()),
                )
                .child(
                    caption(format!("/ {limit}"))
                        .text_size(px(20.))
                        .line_height(px(28.))
                        .text_color(rgb(0x656563)),
                ),
        )
        .child(row().gap(px(4.)).children((0..limit.min(16)).map(|i| {
            div()
                .flex_1()
                .h(px(8.))
                .rounded(px(2.))
                .bg(rgb(if i < used { 0xe76a30 } else { 0x313131 }))
        })))
        .child(
            caption(if used > 0 {
                format!(
                    "{} slots available for new tasks.",
                    limit.saturating_sub(used)
                )
            } else {
                "All execution slots are available.".into()
            })
            .mt(px(12.))
            .mb(px(24.)),
        )
        .children(
            [
                ("new_issue", "New issue"),
                ("pr_review", "PR review"),
                ("pr_approved", "PR approved"),
                ("release", "Release"),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (key, name))| {
                let record = &data["by_trigger"][key];
                row()
                    .justify_between()
                    .py(px(8.))
                    .when(i > 0, |r| r.border_t_1().border_color(rgb(0x313131)))
                    .child(caption(name))
                    .child(
                        title(format!(
                            "{} / {}",
                            count(&record["active"]),
                            count(&record["limit"])
                        ))
                        .font_weight(FontWeight::MEDIUM),
                    )
            }),
        )
        .child(
            col()
                .mt(px(16.))
                .pt(px(16.))
                .mb(px(16.))
                .gap(px(12.))
                .border_t_1()
                .border_color(rgb(0x313131))
                .children([("C", "Codex", 0x9c9c9a), ("O", "OpenCode", 0xc1ad8e)].map(
                    |(letter, name, color)| {
                        row()
                            .gap(px(8.))
                            .child(
                                row()
                                    .size(px(24.))
                                    .justify_center()
                                    .rounded(px(4.))
                                    .border_1()
                                    .border_color(rgb(if letter == "O" {
                                        0x4c4439
                                    } else {
                                        0x393937
                                    }))
                                    .bg(rgb(0x272727))
                                    .child(caption(letter).text_color(rgb(color))),
                            )
                            .child(caption(name).flex_1().text_color(rgb(0xbebebc)))
                            .child(caption("CLI"))
                    },
                )),
        )
        .child(
            link("adjust", "Adjust concurrency", cx, |this, cx| {
                this.navigate(Page::Settings, cx)
            })
            .child(icon("arrow-right", 15., 0x8d8d8b)),
        )
}

fn setup(token: bool, narrow: bool, cx: &mut Context<Desktop>) -> Div {
    let checklist = row().flex_wrap().mt(px(12.)).gap(px(16.)).children(
        [("Source connector", token), ("Access and scope", false)].map(|(name, done)| {
            let color = if done { 0xb0b0ae } else { 0x8a8a88 };
            row()
                .gap(px(4.))
                .child(icon("check-circle", 16., color))
                .child(caption(name).text_color(rgb(color)))
        }),
    );
    let instructions = col().flex_1().min_w_0().gap(px(4.))
        .child(eyebrow("START WITH THE ESSENTIALS").font_weight(FontWeight::SEMIBOLD).text_color(rgb(0x9b9b99)))
        .child(title("Set up your first production line").text_size(px(if narrow{16.}else{18.})).line_height(px(28.)).font_weight(FontWeight::MEDIUM))
        .child(caption("Add a GitHub Issues or Azure DevOps connector in Sources and configure its access and scope.").line_height(px(20.)))
        .child(checklist);
    let robot = row()
        .size(px(64.))
        .justify_center()
        .rounded(px(12.))
        .bg(rgb(0x313131))
        .border_1()
        .border_color(rgb(0x41413f))
        .child(icon("robot", 32., 0xadadab));
    let setup = button("setup", "Set up Factory", true, cx, |this, _, cx| {
        this.navigate(Page::Sources, cx)
    })
    .text_size(px(12.))
    .h(px(38.))
    .px(px(12.))
    .rounded(px(6.))
    .child(icon("arrow-right", 17., 0xffffff));
    row()
        .p(px(24.))
        .gap(px(if narrow { 16. } else { 24. }))
        .border_1()
        .border_color(rgb(0x393937))
        .rounded(px(8.))
        .bg(rgb(0x272727))
        .mb(px(32.))
        .when(!narrow, |r| r.child(robot))
        .child(instructions)
        .child(setup)
}

fn first_task(ready: &[&Value]) -> String {
    if ready.is_empty() {
        return "Set up a source connector to discover work.".into();
    }
    let mut prefixes = HashSet::new();
    for source in ready.iter().filter(|s| source_supports(s, "new_issue")) {
        if source["type"] == "azure_devops" {
            return "Create a Work Item in a mapped project with the configured title prefix."
                .into();
        }
        prefixes.insert(source["issue_title_prefix"].as_str().unwrap_or("[AI]"));
    }
    match prefixes.len() {
        0 => "Request a PR review from the configured Azure DevOps reviewer.".into(),
        1 => format!("Open an issue whose title starts with {} in a connected repository. Your workflow starts automatically.", prefixes.into_iter().next().unwrap()),
        _ => "Open an issue in a connected repository and start its title with the prefix configured for that source in Sources. Your workflow starts automatically.".into()
    }
}

impl Desktop {
    pub(crate) fn overview(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let w = window.viewport_size().width;
        let narrow = w <= px(1200.);
        let sources = items(&self.settings["source_connectors"]);
        let ready: Vec<_> = sources
            .iter()
            .filter(|source| source_ready(source))
            .collect();
        let metrics = &self.snapshot["metrics"];
        let runs = items(&self.snapshot["runs"]);
        let mut recent: Vec<_> = runs
            .iter()
            .filter(|r| active(string(&r["status"])))
            .take(5)
            .collect();
        let active = !recent.is_empty();
        if !active {
            recent.extend(runs.iter().take(5));
        }
        let stats = row()
            .items_stretch()
            .gap(px(if narrow { 12. } else { 16. }))
            .mb(px(24.))
            .children(
                [
                    (
                        "Running",
                        count(&metrics["running"]),
                        "lightning",
                        "runs executing",
                    ),
                    (
                        "Queued",
                        count(&metrics["queued"]),
                        "queue",
                        "waiting for their turn",
                    ),
                    (
                        "Completed",
                        count(&metrics["succeeded"]),
                        "check-circle",
                        "tasks finished",
                    ),
                    (
                        "Need attention",
                        needs_attention(runs) as u64,
                        "warning-circle",
                        "failed or interrupted",
                    ),
                ]
                .into_iter()
                .enumerate()
                .map(|(i, (name, n, symbol, note))| {
                    panel()
                        .rounded(px(8.))
                        .flex_1()
                        .min_w_0()
                        .p(px(if narrow { 16. } else { 24. }))
                        .when(i == 0, |el| {
                            el.bg(rgb(0x272727)).border_color(rgb(0x514033))
                        })
                        .child(row().justify_between().child(caption(name)).child(icon(
                            symbol,
                            20.,
                            if i == 0 { 0xeb8b57 } else { 0x9ba58f },
                        )))
                        .child(
                            div()
                                .mt(px(16.))
                                .mb(px(8.))
                                .text_size(px(36.))
                                .line_height(px(40.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(if i == 0 { 0xeb8b57 } else { 0xececea }))
                                .child(format!("{n:02}")),
                        )
                        .child(caption(note))
                }),
            );
        let activity = panel()
            .rounded(px(8.))
            .min_w_0()
            .flex_1()
            .child(
                panel_head()
                    .child(
                        row()
                            .gap(px(12.))
                            .child(dot(0xa0a09e))
                            .child(title(if active {
                                "On the production line"
                            } else {
                                "Recent activity"
                            })),
                    )
                    .child(
                        link("view-runs", "View runs", cx, |this, cx| {
                            this.navigate(Page::Runs, cx)
                        })
                        .child(icon("arrow-up-right", 15., 0xaeaeac)),
                    ),
            )
            .child(if recent.is_empty() {
                empty("Ready for the first task", first_task(&ready), true).into_any_element()
            } else {
                table(&recent, cx).into_any_element()
            })
            .child(
                footer()
                    .child(live("Listening for run events"))
                    .child(caption(format!("{} total tasks", count(&metrics["total"])))),
            );
        let mut flows = col().gap(px(16.));
        for (row_index, chunk) in items(&self.settings["flows"]).chunks(3).enumerate() {
            let cards = row().items_stretch().gap(px(16.)).children((0..3).map(|i| {
                let Some(flow) = chunk.get(i) else {
                    return div().flex_1().into_any_element();
                };
                let kind = TRIGGERS.iter().find(|t| t.0 == string(&flow["id"]));
                let name = kind.map(|t| t.1).unwrap_or_else(|| string(&flow["name"]));
                let nodes = items(&flow["nodes"]);
                let agents = nodes
                    .iter()
                    .map(|n| string(&n["agent"]))
                    .collect::<HashSet<_>>()
                    .len();
                let enabled = flow["enabled"] == true;
                let index = row_index * 3 + i + 1;
                panel()
                    .rounded(px(8.))
                    .flex_1()
                    .min_w_0()
                    .p(px(if narrow { 16. } else { 24. }))
                    .id(("flow-summary", index))
                    .tab_index(0)
                    .focus_visible(|r| r.border_color(rgb(0xe76a30)))
                    .cursor_pointer()
                    .hover(|el| el.bg(rgb(0x272727)).border_color(rgb(0x4a4a48)))
                    .on_click(cx.listener(|this, _, _, cx| this.navigate(Page::Workflows, cx)))
                    .child(
                        row()
                            .justify_between()
                            .child(
                                row()
                                    .size(px(40.))
                                    .justify_center()
                                    .bg(rgb(0x272727))
                                    .rounded(px(8.))
                                    .border_1()
                                    .border_color(rgb(0x393937))
                                    .child(icon("git-branch", 21., 0x9c9c9a)),
                            )
                            .child(
                                row()
                                    .gap(px(4.))
                                    .child(
                                        dot(if enabled { 0xa3a3a1 } else { 0x898987 }).size(px(4.)),
                                    )
                                    .child(caption(if enabled { "Active" } else { "Paused" })),
                            ),
                    )
                    .child(
                        row()
                            .gap(px(8.))
                            .mt(px(24.))
                            .child(caption(format!("{index:02}")))
                            .child(title(name.to_owned())),
                    )
                    .child(
                        caption(kind.map(|t| t.3).unwrap_or_default())
                            .line_height(px(20.))
                            .min_h(px(if narrow { 60. } else { 40. }))
                            .mt(px(8.)),
                    )
                    .child(
                        row()
                            .justify_between()
                            .mt(px(24.))
                            .pt(px(16.))
                            .border_t_1()
                            .border_color(rgb(0x313131))
                            .child(caption(format!(
                                "{} step{} · {agents} agent{}",
                                nodes.len(),
                                if nodes.len() == 1 { "" } else { "s" },
                                if agents == 1 { "" } else { "s" }
                            )))
                            .child(icon("arrow-right", 17., 0xa4af96)),
                    )
                    .into_any_element()
            }));
            flows = flows.child(cards);
        }
        col()
            .w_full()
            .child(
                row()
                    .justify_between()
                    .mb(px(32.))
                    .child(page_title(
                        "YOUR TEAM, IN MOTION".into(),
                        "Factory overview".into(),
                        "From the first issue to the final merge, all connected.".into(),
                        true,
                    ))
                    .child(caption(Local::now().format("%B %-d, %Y").to_string())),
            )
            .child(stats)
            .when(ready.is_empty(), |el| {
                el.child(setup(
                    sources.iter().any(|s| s["has_token"] == true),
                    narrow,
                    cx,
                ))
            })
            .child(
                row()
                    .items_stretch()
                    .gap(px(24.))
                    .mb(px(40.))
                    .child(activity)
                    .child(capacity(
                        &self.snapshot["capacity"],
                        if narrow {
                            224.
                        } else if w >= px(1600.) {
                            288.
                        } else {
                            256.
                        },
                        cx,
                    )),
            )
            .child(
                row()
                    .justify_between()
                    .mb(px(24.))
                    .child(
                        col()
                            .gap(px(4.))
                            .child(eyebrow("AUTOMATIONS").font_weight(FontWeight::SEMIBOLD))
                            .child(
                                title("Four entry points. One team.")
                                    .text_size(px(20.))
                                    .line_height(px(28.))
                                    .font_weight(FontWeight::MEDIUM),
                            ),
                    )
                    .child(
                        link("edit-flows", "Edit workflows", cx, |this, cx| {
                            this.navigate(Page::Workflows, cx)
                        })
                        .child(icon("arrow-up-right", 15., 0xaeaeac)),
                    ),
            )
            .child(flows)
            .child(
                row()
                    .justify_between()
                    .mt(px(32.))
                    .child(
                        row()
                            .gap(px(8.))
                            .child(icon("clock", 14., 0x929290))
                            .child(caption(format!(
                                "Last source check: {}",
                                date(string(&self.snapshot["service"]["last_poll_at"]))
                            ))),
                    )
                    .child(caption("AI Factory · Build with intent.")),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{first_task, needs_attention, source_ready};
    use serde_json::{Value, json};

    #[test]
    fn onboarding_follows_ready_sources_and_their_supported_triggers() {
        let scope = json!({"project_id":"11111111-1111-4111-8111-111111111111","repository_id":"22222222-2222-4222-8222-222222222222"});
        let mut azure = json!({
            "id":"azure","label":"Azure","type":"azure_devops",
            "account":"33333333-3333-4333-8333-333333333333",
            "has_token":true,"owners":[],"authors":[],"reviewers":[],
            "azure_devops":{"organization":"contoso","repositories":[scope],"boards":[]}
        });
        let github = json!({"id":"github","label":"GitHub","account":"dev","type":"github_issues","has_token":true,"owners":["example"],"issue_title_prefix":"bot:"});
        let hint = |sources: &[&Value]| {
            first_task(
                &sources
                    .iter()
                    .copied()
                    .filter(|s| source_ready(s))
                    .collect::<Vec<_>>(),
            )
        };
        assert_eq!(
            hint(&[&azure]),
            "Request a PR review from the configured Azure DevOps reviewer."
        );
        assert!(hint(&[&azure, &github]).contains("starts with bot:"));
        azure["azure_devops"]["boards"] = json!([scope]);
        assert_eq!(
            hint(&[&azure]),
            "Create a Work Item in a mapped project with the configured title prefix."
        );
        assert!(hint(&[&github, &azure]).contains("Work Item"));
        azure["has_token"] = json!(false);
        assert_eq!(
            hint(&[&azure]),
            "Set up a source connector to discover work."
        );
    }

    #[test]
    fn attention_resolves_approvals_across_heads_without_counting_pending_retries() {
        let run = |repo: &str, id: &str, status: &str, n: u64| json!({"repository":repo,"trigger_id":"pr_approved","number":1,"id":id,"event_id":id,"status":status,"created_at":format!("2026-01-01T00:00:00.{n:09}Z")});
        let data = [
            run("A/B", "x", "failed", 1),
            run("a/b", "a", "succeeded", 2),
            run("C/D", "o", "blocked", 3),
            run("C/D", "p", "running", 4),
        ];
        assert_eq!(needs_attention(&data), 1);
    }
}
