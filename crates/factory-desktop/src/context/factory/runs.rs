use super::*;
use chrono::{DateTime, Local};
use factory_core::{DeleteRunOutcome, NodeRun, RunDetail, RunView};
use std::collections::{HashMap, HashSet};

mod detail;
mod log;
mod overview;

const TRIGGERS: [(&str, &str, &str, &str); 4] = [
    (
        "new_issue",
        "New task",
        "Prefixed issue",
        "Open issues whose titles start with the New issue prefix configured for their GitHub source, created by allowed authors.",
    ),
    (
        "pr_approved",
        "PR approved",
        "PR approved",
        "Current head approvals or OK comments merge the PR, then bump its version based on the diff.",
    ),
    (
        "pr_review",
        "Review requested",
        "PR review",
        "Review requests sent to your configured reviewers.",
    ),
    (
        "release",
        "Release",
        "Release",
        "Open issues whose trimmed title starts with the Release prefix configured for their GitHub source. Letter case matters. Created by allowed authors. Disabled by default.",
    ),
];

#[derive(Default)]
pub(super) struct History {
    tab: usize,
    search: Option<Entity<InputState>>,
    trigger: usize,
    menu: bool,
    serial: u64,
    detail: Option<Session>,
}

struct Session {
    id: String,
    loading: bool,
    pending: bool,
    processing: bool,
    view: Option<RunView>,
    load_error: String,
    node: String,
    raw: bool,
    follow: bool,
    logs: log::Document,
    scroll: ListState,
    expanded: HashSet<(usize, usize, &'static str)>,
    show_result: bool,
}

impl History {
    pub(super) fn leave(&mut self) {
        self.serial += 1;
        self.detail = None;
        self.menu = false;
    }
}

fn string(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}
fn items(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn count(value: &Value) -> u64 {
    value.as_u64().unwrap_or_default()
}
fn active(status: &str) -> bool {
    matches!(status, "running" | "queued")
}
fn date(value: &str) -> String {
    if value.is_empty() {
        return "—".into();
    }
    DateTime::parse_from_rfc3339(value)
        .map(|d| {
            d.with_timezone(&Local)
                .format("%b %d, %I:%M %p")
                .to_string()
        })
        .unwrap_or_else(|_| value.into())
}
fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(rgb(0x929290))
        .child(text.into())
}
fn title(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(14.))
        .line_height(px(20.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(0xd1d1cf))
        .child(text.into())
}
fn eyebrow(text: &str) -> Div {
    row()
        .text_size(px(12.))
        .line_height(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(0x858583))
        .child(
            row()
                .id(SharedString::from(text.to_owned()))
                .role(Role::Label)
                .aria_label(text.to_owned())
                .gap(px(1.5))
                .children(text.chars().map(|ch| div().child(ch.to_string()))),
        )
}
fn page_title(overline: String, name: String, subline: String, overview: bool) -> Div {
    col()
        .flex_1()
        .min_w_0()
        .gap(px(8.))
        .child(if overview || overline == "OPERATIONS CENTER" {
            eyebrow(&overline)
        } else {
            caption(overline)
        })
        .child(
            row()
                .text_size(px(28.))
                .line_height(px(36.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(div().min_w_0().child(name))
                .when(overview, |r| {
                    r.child(div().text_color(rgb(0xe76a30)).child("."))
                }),
        )
        .child(caption(subline).text_size(px(14.)).line_height(px(20.)))
}
fn dot(color: u32) -> Div {
    div().size(px(6.)).rounded_full().bg(rgb(color))
}
fn live(label: &'static str) -> Div {
    row().gap(px(8.)).child(dot(0xa0a09e)).child(caption(label))
}
fn link(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    cx: &mut Context<Desktop>,
    action: impl Fn(&mut Desktop, &mut Context<Desktop>) + 'static,
) -> Stateful<Div> {
    row()
        .id(id.into())
        .tab_index(0)
        .focus_visible(|el| el.text_color(rgb(0xed966a)))
        .cursor_pointer()
        .gap(px(8.))
        .text_size(px(12.))
        .line_height(px(20.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(0xaeaeac))
        .hover(|el| el.text_color(rgb(0xed966a)))
        .child(label.into())
        .on_click(cx.listener(move |this, _, _, cx| {
            action(this, cx);
            cx.notify();
        }))
}
fn panel_head() -> Div {
    row()
        .justify_between()
        .gap(px(16.))
        .p(px(24.))
        .border_b_1()
        .border_color(rgb(0x313131))
}
fn footer() -> Div {
    row()
        .justify_between()
        .px(px(24.))
        .py(px(12.))
        .border_t_1()
        .border_color(rgb(0x313131))
}
fn empty(title_text: &'static str, desc: String, overview: bool) -> Div {
    col()
        .items_center()
        .text_center()
        .py(px(if overview { 40. } else { 48. }))
        .px(px(24.))
        .child(
            row()
                .size(px(64.))
                .justify_center()
                .rounded(px(12.))
                .border_1()
                .border_color(rgb(0x393937))
                .bg(rgb(0x272727))
                .child(icon("tray", 32., 0x9c9c9a)),
        )
        .child(
            title(title_text)
                .font_weight(FontWeight::MEDIUM)
                .mt(px(16.)),
        )
        .child(
            caption(desc)
                .mt(px(8.))
                .line_height(px(20.))
                .max_w(px(384.)),
        )
}
fn badge(status: &str) -> Div {
    let (border, color) = match status {
        "running" => (0x72593a, 0xe8b072),
        "succeeded" => (0x474745, 0xababa9),
        "failed" | "blocked" => (0x78513a, 0xe6a881),
        "interrupted" => (0x6d603a, 0xd6c17b),
        _ => (0x3b3b39, 0x9b9b99),
    };
    let mut name = if status == "succeeded" {
        "Completed".to_owned()
    } else {
        status.to_owned()
    };
    if let Some(first) = name.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    row()
        .flex_shrink_0()
        .gap(px(4.))
        .bg(rgb(0x272727))
        .border_1()
        .border_color(rgb(border))
        .rounded(px(4.))
        .px(px(8.))
        .py(px(4.))
        .child(dot(color).size(px(4.)))
        .child(caption(name).text_color(rgb(color)))
}
fn table(runs: &[&Value], cx: &mut Context<Desktop>) -> Stateful<Div> {
    let line = || row().px(px(24.)).gap(px(16.)).min_w(px(760.)).w_full();
    let head = line()
        .py(px(12.))
        .child(caption("Task").flex_1())
        .child(caption("Trigger").w(px(110.)))
        .child(caption("Status").w(px(106.)))
        .child(caption("Current step").w(px(116.)))
        .child(caption("Started").w(px(130.)))
        .child(div().w(px(16.)));
    col()
        .id("runs-table")
        .overflow_x_scroll()
        .child(head)
        .children(runs.iter().map(|r| {
            let id = string(&r["id"]).to_owned();
            let kind = string(&r["trigger_id"]);
            let trigger = TRIGGERS
                .iter()
                .find(|t| t.0 == kind)
                .map(|t| t.2)
                .unwrap_or(kind);
            let started = r["started_at"]
                .as_str()
                .unwrap_or_else(|| string(&r["created_at"]));
            line()
                .id(SharedString::from(format!("open-{id}")))
                .tab_index(0)
                .focus_visible(|el| el.bg(rgb(0x313131)))
                .cursor_pointer()
                .py(px(16.))
                .border_t_1()
                .border_color(rgb(0x313131))
                .hover(|el| el.bg(rgb(0x272727)))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(4.))
                        .child(
                            title(string(&r["title"]).to_owned())
                                .text_size(px(12.))
                                .font_weight(FontWeight::MEDIUM)
                                .truncate(),
                        )
                        .child(
                            caption(format!("{}  #{}", string(&r["repository"]), r["number"]))
                                .truncate(),
                        ),
                )
                .child(
                    row()
                        .gap(px(4.))
                        .w(px(110.))
                        .child(icon("git-branch", 14., 0x929290))
                        .child(caption(trigger.to_owned())),
                )
                .child(row().w(px(106.)).child(badge(string(&r["status"]))))
                .child(
                    caption(r["current_step"].as_str().unwrap_or("—").to_owned())
                        .w(px(116.))
                        .truncate(),
                )
                .child(caption(date(started)).w(px(130.)))
                .child(icon("arrow-up-right", 16., 0x929290))
                .on_click(cx.listener(move |this, _, _, cx| this.open_run(id.clone(), cx)))
        }))
}

impl Desktop {
    pub(super) fn runs(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(session) = self.history.detail.as_ref() {
            return session.render_detail(window, cx);
        }
        let narrow = window.viewport_size().width <= px(1200.);
        let search_state = self.history.search.get_or_insert_with(|| {
            let state =
                cx.new(|cx| InputState::new(window, cx).placeholder("Search task or repository"));
            cx.subscribe(&state, |_, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })
            .detach();
            state
        });
        let query = search_state.read(cx).value().to_lowercase();
        let search = row()
            .w(px(197.))
            .h(px(38.))
            .px(px(12.))
            .gap(px(8.))
            .rounded(px(6.))
            .border_1()
            .border_color(rgb(0x393937))
            .bg(rgb(0x272727))
            .child(icon("magnifying-glass", 17., 0x939391))
            .child(
                div().min_w_0().flex_1().child(
                    Input::new(search_state)
                        .appearance(false)
                        .aria_label("Search runs")
                        .px_0()
                        .text_size(px(12.)),
                ),
            );
        let h = &self.history;
        let all = items(&self.snapshot["runs"]);
        let running = all.iter().filter(|r| active(string(&r["status"]))).count();
        let filtered: Vec<_> = all
            .iter()
            .filter(|r| {
                let running = active(string(&r["status"]));
                (h.tab == 2 || (h.tab == 0) == running)
                    && (h.trigger == 0 || r["trigger_id"] == TRIGGERS[h.trigger - 1].0)
                    && (query.is_empty()
                        || format!(
                            "{} {} {} {}",
                            string(&r["title"]),
                            string(&r["repository"]),
                            r["number"],
                            string(&r["id"])
                        )
                        .to_lowercase()
                        .contains(&query))
            })
            .collect();
        let tabs = row()
            .gap(px(4.))
            .p(px(4.))
            .bg(rgb(0x181818))
            .border_1()
            .border_color(rgb(0x333331))
            .rounded(px(6.))
            .children(
                [
                    format!("Running {running}"),
                    "History".into(),
                    "All runs".into(),
                ]
                .into_iter()
                .enumerate()
                .map(|(i, name)| {
                    link(format!("runs-tab-{i}"), name, cx, move |this, _| {
                        this.history.tab = i
                    })
                    .font_weight(FontWeight::NORMAL)
                    .px(px(12.))
                    .py(px(4.))
                    .rounded(px(4.))
                    .when(i == h.tab, |el| {
                        el.bg(rgb(0x313131)).text_color(rgb(0xcfcfcd))
                    })
                }),
            );
        let options: Vec<_> = std::iter::once("All triggers")
            .chain(TRIGGERS.iter().map(|t| t.1))
            .collect();
        let filter = col()
            .relative()
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                if this.history.menu && ev.keystroke.key == "escape" {
                    this.history.menu = false;
                    cx.notify();
                }
            }))
            .child(
                link("run-filter", options[h.trigger], cx, |this, _| {
                    this.history.menu = !this.history.menu
                })
                .p(px(9.))
                .w(px(if narrow { 192. } else { 145. }))
                .font_weight(FontWeight::NORMAL)
                .justify_between()
                .rounded(px(6.))
                .border_1()
                .border_color(rgb(0x393937))
                .bg(rgb(0x272727))
                .child(icon("caret-down", 14., 0x929290)),
            )
            .when(h.menu, |el| {
                el.child(deferred(
                    panel()
                        .absolute()
                        .top(px(42.))
                        .right_0()
                        .w(px(164.))
                        .p(px(4.))
                        .shadow_lg()
                        .occlude()
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                            this.history.menu = false;
                            cx.notify();
                        }))
                        .children(options.into_iter().enumerate().map(|(i, name)| {
                            link(format!("filter-{i}"), name, cx, move |this, _| {
                                this.history.trigger = i;
                                this.history.menu = false;
                            })
                            .p(px(8.))
                            .hover(|el| el.bg(rgb(0x313131)))
                        })),
                ))
            });
        let toolbar = row()
            .justify_between()
            .when(narrow, |r| r.flex_col().items_start())
            .gap(px(16.))
            .py(px(16.))
            .px(px(24.))
            .child(tabs)
            .child(
                row()
                    .gap(px(12.))
                    .when(narrow, |r| r.w_full().justify_between())
                    .child(search)
                    .child(filter),
            );
        let body = if !filtered.is_empty() {
            table(&filtered, cx).into_any_element()
        } else {
            let (name, desc) = if !query.is_empty() {
                (
                    "No matches found",
                    "Try another name, number or repository.",
                )
            } else if h.tab == 0 {
                (
                    "The line is standing by",
                    "New tasks appear as soon as they are detected. Agents run your workflow automatically.",
                )
            } else {
                (
                    "No runs yet",
                    "Your history appears here after the first task.",
                )
            };
            empty(name, desc.into(), false).into_any_element()
        };
        let deletions = items(&self.snapshot["deletions"]);
        let page_heading = row()
            .justify_between()
            .child(page_title(
                "OPERATIONS CENTER".into(),
                "Runs".into(),
                "Every task, every step. All in real time.".into(),
                false,
            ))
            .child(live("Live updates"));
        let mut content = col().w_full().gap(px(32.)).child(page_heading);
        if !deletions.is_empty() {
            let warning = "Some files may already be deleted. There is no restoration. Retry deletion to finish cleanup.";
            let pending = panel()
                .child(panel_head().child(title("Pending deletions")))
                .child(caption(warning).p(px(16.)))
                .children(deletions.iter().map(|d| {
                    let id = string(&d["run_id"]).to_string();
                    let info = col()
                        .child(title(string(&d["title"]).to_owned()))
                        .child(caption(format!(
                            "{} #{} · Attempt {} · {id}",
                            string(&d["repository"]),
                            d["number"],
                            d["attempt"]
                        )))
                        .child(caption(string(&d["last_error"]).to_owned()));
                    panel_head().child(info).child(button(
                        format!("cleanup-{id}"),
                        "Open cleanup",
                        false,
                        cx,
                        move |this, _, cx| this.open_run(id.clone(), cx),
                    ))
                }));
            content = content.child(pending);
        }
        let count = filtered.len();
        let summary = footer()
            .child(caption(format!(
                "{count} {}",
                if count == 1 { "run" } else { "runs" }
            )))
            .child(caption("Local SQLite · Event driven updates"));
        content
            .child(
                panel()
                    .rounded(px(8.))
                    .child(toolbar)
                    .child(body)
                    .child(summary),
            )
            .into_any_element()
    }
}
