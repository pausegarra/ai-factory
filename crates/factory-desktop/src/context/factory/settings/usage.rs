use super::*;
use chrono::{DateTime, Local, Utc};
use factory_core::context::factory::application::dto::agent_usage::{
    AgentUsage, UsageCode, UsageEntry, UsageMetric, UsageMetricKind, UsageStatus,
};

const AGENTS: [(&str, &str); 3] = [
    ("codex", "Codex"),
    ("opencode", "OpenCode"),
    ("antigravity", "Antigravity"),
];

#[derive(Default)]
pub(super) struct Usage {
    generation: uuid::Uuid,
    sections: [Section; 3],
    pub(super) visible: bool,
}

#[derive(Default)]
struct Section {
    loading: bool,
    no_accounts: bool,
    error: Option<UsageCode>,
    entries: Vec<(UsageEntry, Option<UsageCode>)>,
}

fn available(entry: &UsageEntry) -> bool {
    entry.observation.status == UsageStatus::Available && !entry.observation.metrics.is_empty()
}

impl Section {
    fn update(&mut self, agent: &str, result: Option<AgentUsage>) {
        self.loading = false;
        self.no_accounts = false;
        let preserve = agent != "antigravity";
        match result {
            Some(data) if data.status != UsageStatus::Error => {
                self.error = data.code;
                self.no_accounts = data.status == UsageStatus::NoAccounts;
                self.entries = data
                    .entries
                    .into_iter()
                    .map(|entry| {
                        if preserve
                            && entry.observation.status == UsageStatus::Error
                            && let Some((old, _)) = self
                                .entries
                                .iter()
                                .find(|(old, _)| old.id == entry.id && available(old))
                        {
                            return (
                                old.clone(),
                                Some(entry.observation.code.unwrap_or(UsageCode::QueryFailed)),
                            );
                        }
                        (entry, None)
                    })
                    .collect();
            }
            data => {
                self.error = Some(
                    data.and_then(|data| data.code)
                        .unwrap_or(UsageCode::QueryFailed),
                );
                if preserve {
                    for (entry, stale) in &mut self.entries {
                        if available(entry) {
                            *stale = self.error.clone();
                        }
                    }
                } else {
                    self.entries.clear();
                }
            }
        }
    }
}

fn message(agent: &str, code: &UsageCode) -> &'static str {
    match code {
        UsageCode::SignInPending => "Sign-in pending. Usage cannot be queried yet.",
        UsageCode::SignInFailed => "Sign-in failed. Usage is unavailable for this account.",
        UsageCode::NotConnected if agent == "opencode" => {
            "No OpenCode Console account is signed in. Limits for other providers are not reported here."
        }
        UsageCode::NotConnected => "This account is not connected. Usage is unavailable.",
        UsageCode::Unsupported => "This CLI version does not expose compatible quota data.",
        UsageCode::NoQuotaData => "No compatible quota data was reported.",
        UsageCode::CliMissing => "The agent CLI could not be found. Check its path in Settings.",
        UsageCode::TimedOut => "The usage query timed out. Try Refresh.",
        UsageCode::HomeUnavailable => {
            "This account's managed home is unavailable. Check the account in Settings."
        }
        UsageCode::Stopping => "Factory is stopping. Usage is unavailable.",
        _ => "Could not query usage. Try Refresh.",
    }
}

fn reset_text(reset: DateTime<Utc>, now: DateTime<Utc>) -> String {
    if reset <= now {
        return "Reset time reached".into();
    }
    let minutes = (reset - now).num_minutes();
    let (d, h, m) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    match (d, h, m) {
        (0, 0, 0) => "Resets in <1m".into(),
        (0, 0, _) => format!("Resets in {m}m"),
        (0, _, _) => format!("Resets in {h}h {m}m"),
        _ => format!("Resets in {d}d {h}h {m}m"),
    }
}

fn window_label(agent: &str, metric: &UsageMetric) -> Option<&'static str> {
    match (agent, metric.period.as_deref()) {
        ("codex" | "antigravity", Some("300 minutes")) => Some("5 hour window"),
        ("codex" | "antigravity", Some("10080 minutes")) => Some("Weekly window"),
        ("opencode", _)
            if matches!(metric.id.as_str(), "opencode:weekly" | "weekly")
                || metric.label == "weekly" =>
        {
            Some("Weekly window")
        }
        _ => None,
    }
}

fn metric_view(agent: &str, metric: &UsageMetric) -> Div {
    let remaining = if agent == "antigravity" {
        (metric.value * 100.).round() / 100.
    } else {
        metric.value
    };
    let mut row = col()
        .flex_1()
        .min_w(px(180.))
        .gap(px(4.))
        .my(px(12.))
        .child(label(metric.label.clone()).font_weight(FontWeight::MEDIUM))
        .children(window_label(agent, metric).map(note))
        .child(label(format!("Remaining: {remaining}%")))
        .child(
            div()
                .w_full()
                .h(px(8.))
                .rounded(px(4.))
                .bg(rgb(0x313131))
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .bg(rgb(0xe76a30))
                        .w(relative(metric.value as f32 / 100.)),
                ),
        );
    if let Some(reset) = metric
        .resets_at
        .as_ref()
        .and_then(|v| DateTime::parse_from_rfc3339(v).ok())
    {
        row = row
            .child(note(reset_text(reset.into(), Utc::now())))
            .child(note(format!(
                "Resets {}",
                reset.with_timezone(&Local).format("%x %X")
            )));
    }
    row
}

fn usage_view(agent: &str, name: &'static str, section: &Section) -> Div {
    let mut block = col().gap(px(8.)).child(
        label(name)
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(16.)),
    );
    if section.loading {
        block = block.child(muted("Checking usage…"));
    } else if let Some(code) = &section.error {
        block = block.child(muted(message(agent, code)));
    } else if section.no_accounts {
        block = block.child(muted("No Codex accounts configured."));
    }
    let mut accounts = if agent == "codex" {
        row().items_start().flex_wrap()
    } else {
        col()
    };
    for (entry, stale) in &section.entries {
        let mut card = col()
            .gap(px(4.))
            .p(px(16.))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(0x4b4b49))
            .bg(rgb(0x272727))
            .when(agent == "codex", |d| d.flex_1().min_w(px(260.)))
            .child(label(entry.label.clone()).font_weight(FontWeight::SEMIBOLD));
        if let Some(code) = stale {
            card = card.child(note("Previous data. Refresh failed.").text_color(rgb(0xdb8279)));
            if section.error.is_none() {
                card = card.child(note(message(agent, code)));
            }
        }
        let observation = &entry.observation;
        let mut metrics = if agent == "antigravity" {
            row().items_start().flex_wrap().gap(px(24.))
        } else {
            col()
        };
        let mut seen = false;
        if observation.status == UsageStatus::Available {
            for metric in &observation.metrics {
                if metric.kind == UsageMetricKind::Remaining
                    && metric.unit == "percent"
                    && metric.validate().is_ok()
                {
                    metrics = metrics.child(metric_view(agent, metric));
                    seen = true;
                }
            }
        }
        if let Some(code) = &observation.code {
            card = card.child(note(message(agent, code)));
        } else if !seen {
            card = card.child(note(if agent == "opencode" {
                "Remaining percentage is not available from this OpenCode response."
            } else {
                "Remaining percentage is not available for this account."
            }));
        }
        accounts = accounts.child(card.child(metrics));
    }
    block.child(accounts.gap(px(12.)))
}

impl Desktop {
    pub(crate) fn open_usage(&mut self, cx: &mut Context<Self>) {
        if self.preferences.usage.visible {
            return;
        }
        self.preferences.usage.visible = true;
        self.preferences.usage.generation = uuid::Uuid::new_v4();
        self.preferences.usage.sections = Default::default();
        self.refresh_usage(cx);
        self.usage_tick(self.preferences.usage.generation, cx);
    }

    fn usage_tick(&self, ticket: uuid::Uuid, cx: &mut Context<Self>) {
        self.task(
            cx,
            async {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                Ok(())
            },
            move |this, _, cx| {
                if this.preferences.usage.visible && ticket == this.preferences.usage.generation {
                    this.usage_tick(ticket, cx);
                }
            },
        );
    }

    fn refresh_usage(&mut self, cx: &mut Context<Self>) {
        if self.preferences.usage.sections.iter().any(|s| s.loading) {
            return;
        }
        let ticket = self.preferences.usage.generation;
        for (i, (agent, _)) in AGENTS.into_iter().enumerate() {
            self.preferences.usage.sections[i].loading = true;
            let factory = self.factory.clone();
            self.task(
                cx,
                async move { factory.agent_usage(agent).await },
                move |this, result, cx| {
                    let usage = &mut this.preferences.usage;
                    if usage.visible && ticket == usage.generation {
                        usage.sections[i].update(agent, result.ok());
                        cx.notify();
                    }
                },
            );
        }
        cx.notify();
    }

    pub(crate) fn dismiss_preferences(&mut self, cx: &mut Context<Self>) -> bool {
        if self.preferences.usage.visible {
            self.preferences.usage.visible = false;
            self.preferences.usage.generation = uuid::Uuid::nil();
            self.preferences.usage.sections = Default::default();
        } else if self.preferences.editor.take().is_some() {
            self.clear_inputs();
        } else if self.preferences.picker {
            self.preferences.picker = false;
        } else if self.preferences.assignment.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    pub(crate) fn usage_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (title, width, content) = if self.preferences.usage.visible {
            let mut view = col().gap(px(24.));
            for (i, (agent, name)) in AGENTS.into_iter().enumerate() {
                view = view.child(usage_view(agent, name, &self.preferences.usage.sections[i]));
            }
            let loading = self.preferences.usage.sections.iter().any(|s| s.loading);
            view = view.child(
                row().justify_end().child(
                    button("refresh-usage", "Refresh", false, cx, |this, _, cx| {
                        this.refresh_usage(cx)
                    })
                    .when(loading, |d| d.opacity(0.45)),
                ),
            );
            ("Agent usage", 1120., view)
        } else if self.preferences.picker {
            ("Choose a connector", 448., self.picker(cx))
        } else if let Some(editor) = &self.preferences.editor {
            let width = editor.dialog_width();
            let (title, form) = self.editor_form(window, cx);
            (title, width, form)
        } else {
            if let Some(previous) = self.preferences.dialog_focus.take() {
                if previous.is_rendered(window) {
                    previous.focus(window, cx);
                } else {
                    self.focus.focus(window, cx);
                }
            }
            return None;
        };
        let handle = self
            .preferences
            .modal
            .get_or_insert_with(|| cx.focus_handle());
        if self.preferences.dialog_focus.is_none() {
            self.preferences.dialog_focus = window.focused(cx).or_else(|| Some(self.focus.clone()));
            handle.focus(window, cx);
        }
        let head = row()
            .justify_between()
            .child(
                label(title)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(20.)),
            )
            .child(button(
                "close-preferences",
                "Close",
                false,
                cx,
                |this, _, cx| {
                    this.dismiss_preferences(cx);
                },
            ));
        let body = panel()
            .id(title)
            .w(px(width))
            .max_w_full()
            .max_h(window.viewport_size().height - px(32.))
            .overflow_y_scroll()
            .track_focus(handle)
            .tab_group()
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key != "tab" {
                    return;
                }
                let Some(modal) = &this.preferences.modal else {
                    return;
                };
                let backwards = e.keystroke.modifiers.shift;
                let origin = window.focused(cx);
                let advance = |window: &mut Window, cx: &mut App, backwards: bool| {
                    if backwards {
                        window.focus_prev(cx);
                    } else {
                        window.focus_next(cx);
                    }
                };
                advance(window, cx, backwards);
                if !modal.contains_focused(window, cx) {
                    // Wrap within this dialog's tab group, including dynamically added fields.
                    modal.focus(window, cx);
                    advance(window, cx, false);
                    if backwards {
                        let first = window.focused(cx);
                        while modal.contains_focused(window, cx) {
                            let last = window.focused(cx);
                            advance(window, cx, false);
                            if window.focused(cx) == first || !modal.contains_focused(window, cx) {
                                if let Some(last) = last {
                                    last.focus(window, cx);
                                }
                                break;
                            }
                        }
                    }
                    if !modal.contains_focused(window, cx)
                        && let Some(origin) = origin
                    {
                        origin.focus(window, cx);
                    }
                }
                cx.stop_propagation();
                window.prevent_default();
            }))
            .child(
                col()
                    .p(px(24.))
                    .gap(px(24.))
                    .flex_shrink_0()
                    .child(head)
                    .child(content),
            )
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    if this
                        .preferences
                        .editor
                        .as_mut()
                        .is_some_and(|editor| editor.dismiss_board_picker())
                    {
                        cx.notify();
                    } else {
                        this.dismiss_preferences(cx);
                    }
                    cx.stop_propagation();
                }
            }));
        Some(
            row()
                .absolute()
                .inset_0()
                .occlude()
                .justify_center()
                .p(px(16.))
                .bg(rgba(0x00000099))
                .child(body)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn countdown_handles_boundaries() {
        let now = Utc::now();
        for (seconds, expected) in [
            (0, "Reset time reached"),
            (1, "Resets in <1m"),
            (60, "Resets in 1m"),
            (90060, "Resets in 1d 1h 1m"),
        ] {
            assert_eq!(
                reset_text(now + chrono::Duration::seconds(seconds), now),
                expected
            );
        }
    }

    fn available_entry() -> UsageEntry {
        serde_json::from_value(json!({
            "id":"a","label":"A","checked_at":"2026-01-01T00:00:00Z",
            "observation":{"status":"available","metrics":[{"id":"quota","label":"Quota","kind":"remaining","value":22.0,"unit":"percent","period":"300 minutes"}]}
        })).unwrap()
    }

    #[::core::prelude::v1::test]
    fn failed_refresh_distinguishes_stale_entries_from_unavailable_quota() {
        for agent in ["codex", "opencode", "antigravity"] {
            let mut state = Section {
                loading: true,
                entries: vec![(available_entry(), None)],
                ..Default::default()
            };
            state.update(agent, None);
            assert!(!state.loading);
            assert_eq!(state.error, Some(UsageCode::QueryFailed));
            if agent == "antigravity" {
                assert!(state.entries.is_empty());
            } else {
                assert_eq!(state.entries[0].1, Some(UsageCode::QueryFailed));
            }
        }
    }

    #[::core::prelude::v1::test]
    fn each_provider_uses_its_own_quota_window_labels() {
        let mut metric = available_entry().observation.metrics.remove(0);
        assert_eq!(window_label("codex", &metric), Some("5 hour window"));
        assert_eq!(window_label("opencode", &metric), None);
        metric.id = "opencode:weekly".into();
        assert_eq!(window_label("opencode", &metric), Some("Weekly window"));
        metric.period = Some("10080 minutes".into());
        assert_eq!(window_label("antigravity", &metric), Some("Weekly window"));
    }
}
