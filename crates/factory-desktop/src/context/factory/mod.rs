use factory_core::Factory;
use gpui::{prelude::*, *};
use gpui_component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc};
mod runs;
mod settings;
mod shell;
mod sources;
use sources::{source_label, source_ready, source_supports};
mod workflows;

const TRIGGERS: [(&str, &str, &str, &str); 4] = [
    (
        "new_issue",
        "New task",
        "Prefixed issue",
        "Open GitHub issues from allowed authors and Azure Boards Work Items from the configured creator, whose titles start with the New issue prefix for their source.",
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

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Page {
    #[default]
    Overview,
    Runs,
    Workflows,
    Sources,
    Notifications,
    Settings,
}

pub(crate) struct Desktop {
    factory: Arc<Factory>,
    settings: Value,
    saved: Value,
    snapshot: Value,
    page: Page,
    pending: Option<Page>,
    busy: bool,
    polling: bool,
    dirty: bool,
    refreshing: bool,
    again: bool,
    generation: u64,
    notice: String,
    preferences: settings::Preferences,
    flow: workflows::FlowState,
    history: runs::History,
    inputs: HashMap<String, Entity<InputState>>,
    areas: HashMap<String, Entity<TextareaState>>,
    focus: FocusHandle,
    tray: Option<crate::native::Tray>,
}
impl Desktop {
    pub(crate) fn new(
        factory: Arc<Factory>,
        tray: Option<crate::native::Tray>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut this = Self {
            factory,
            tray,
            focus,
            settings: Value::Null,
            saved: Value::Null,
            snapshot: Value::Null,
            page: Page::Overview,
            pending: None,
            busy: false,
            polling: false,
            dirty: false,
            refreshing: false,
            again: false,
            generation: 0,
            notice: String::new(),
            preferences: Default::default(),
            flow: Default::default(),
            history: Default::default(),
            inputs: Default::default(),
            areas: Default::default(),
        };
        this.reload_settings(cx);
        this.refresh(cx);
        this
    }

    fn task<T: Send + 'static>(
        &self,
        cx: &mut Context<Self>,
        future: impl Future<Output = anyhow::Result<T>> + Send + 'static,
        done: impl FnOnce(&mut Desktop, anyhow::Result<T>, &mut Context<Desktop>) + 'static,
    ) {
        let job = tokio::spawn(future);
        cx.spawn(async move |this, cx| {
            let result = job.await.map_err(anyhow::Error::from).and_then(|v| v);
            let _ = this.update(cx, |this, cx| {
                done(this, result, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.refreshing {
            self.again = true;
            return;
        }
        self.refreshing = true;
        let factory = self.factory.clone();
        self.task(
            cx,
            async move { tokio::task::spawn_blocking(move || factory.snapshot()).await? },
            |this, result, cx| {
                this.refreshing = false;
                match result {
                    Ok(snapshot) => {
                        if let Some(tray) = &this.tray {
                            tray.update(&snapshot.metrics);
                        }
                        this.snapshot = json!(snapshot);
                    }
                    Err(e) => this.notice = e.to_string(),
                }
                if std::mem::take(&mut this.again) {
                    this.refresh(cx);
                }
            },
        );
    }

    pub(crate) fn events(&mut self, cx: &mut Context<Self>) {
        self.refresh(cx);
        self.refresh_detail(cx);
    }

    fn reload_settings(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        let factory = self.factory.clone();
        self.task(
            cx,
            async move { tokio::task::spawn_blocking(move || crate::native::load(&factory)).await? },
            move |this, result, _| {
                if generation != this.generation || this.dirty || this.busy {
                    return;
                }
                match result {
                    Ok(settings) => {
                        this.settings = json!(settings);
                        this.saved = this.settings.clone();
                        this.clear_inputs();
                    }
                    Err(e) => this.notice = e.to_string(),
                }
            },
        );
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let settings = match serde_json::from_value::<factory_core::Settings>(self.settings.clone())
        {
            Ok(v) => v,
            Err(e) => {
                self.notice = format!("Invalid settings: {e}");
                cx.notify();
                return;
            }
        };
        self.busy = true;
        self.generation += 1;
        self.notice.clear();
        let factory = self.factory.clone();
        self.task(
            cx,
            async move {
                tokio::task::spawn_blocking(move || crate::native::save(&factory, settings)).await?
            },
            |this, result, cx| {
                this.busy = false;
                match result {
                    Ok(settings) => {
                        this.settings = json!(settings);
                        this.saved = this.settings.clone();
                        this.dirty = false;
                        this.notice = match this.page {
                            Page::Workflows => "Workflow saved. New tasks will use this version.",
                            Page::Sources => "Source settings saved.",
                            Page::Notifications => "Notification settings saved.",
                            _ => "Settings saved.",
                        }
                        .into();
                        this.clear_inputs();
                        this.refresh(cx);
                    }
                    Err(e) => this.notice = format!("{e:#}"),
                }
            },
        );
        cx.notify();
    }

    fn discard(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.settings = self.saved.clone();
        self.notice.clear();
        self.clear_inputs();
        self.dirty = false;
        self.flow = Default::default();
        self.preferences = Default::default();
        cx.notify();
    }

    fn navigate(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if self.dirty && self.page != page {
            self.pending = Some(page);
        } else if self.page != page || page == Page::Runs {
            self.history.leave();
            self.clear_inputs();
            self.page = page;
            self.notice.clear();
            self.preferences = Default::default();
            self.flow = Default::default();
        }
        cx.notify();
    }

    fn clear_inputs(&mut self) {
        self.inputs.clear();
        self.areas.clear();
    }

    #[allow(clippy::too_many_arguments)]
    fn input(
        &mut self,
        id: impl Into<String>,
        value: impl Into<String>,
        placeholder: impl Into<String>,
        multiline: bool,
        masked: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl Fn(&mut Desktop, String, &mut Context<Desktop>) + 'static,
    ) -> AnyElement {
        let id = id.into();
        let value = value.into();
        let placeholder = placeholder.into();
        macro_rules! field {
            ($map:ident,$ty:ident,$view:ident,$mode:ident,$arg:expr) => {{
                let state = self.$map.entry(id).or_insert_with(|| {
                    let input = cx.new(|cx| {
                        $ty::new(window, cx)
                            .$mode($arg)
                            .placeholder(placeholder)
                            .default_value(value)
                    });
                    cx.subscribe(&input, move |this, source, event, cx| {
                        if matches!(event, InputEvent::Change) && !this.busy {
                            change(this, source.read(cx).value().to_string(), cx);
                            cx.notify();
                        }
                    })
                    .detach();
                    input
                });
                $view::new(state)
                    .disabled(self.busy)
                    .when(
                        !multiline
                            && matches!(
                                self.page,
                                Page::Settings | Page::Sources | Page::Notifications
                            ),
                        |input| {
                            gpui_component::Sizable::with_size(input, gpui_component::Size::Large)
                        },
                    )
                    .into_any_element()
            }};
        }
        if multiline {
            field!(areas, TextareaState, Textarea, rows, 5)
        } else {
            field!(inputs, InputState, Input, masked, masked)
        }
    }
}

fn row() -> Div {
    div().flex().flex_row().items_center()
}
fn col() -> Div {
    div().flex().flex_col()
}
fn panel() -> Div {
    col()
        .bg(rgb(0x1f1f1f))
        .border_1()
        .border_color(rgb(0x313131))
        .rounded(px(12.))
}
fn label(text: impl Into<SharedString>) -> Div {
    div().child(text.into())
}
fn muted(text: impl Into<SharedString>) -> Div {
    label(text).text_size(px(12.)).text_color(rgb(0x929290))
}
fn heading(text: impl Into<SharedString>) -> Div {
    label(text)
        .text_size(px(26.))
        .line_height(px(34.))
        .font_weight(FontWeight::SEMIBOLD)
}
fn icon(name: &'static str, size: f32, color: u32) -> Svg {
    svg()
        .path(name)
        .size(px(size))
        .flex_none()
        .text_color(rgb(color))
}
fn button(
    id: impl Into<SharedString>,
    text: impl Into<SharedString>,
    primary: bool,
    cx: &mut Context<Desktop>,
    click: impl Fn(&mut Desktop, &mut Window, &mut Context<Desktop>) + 'static,
) -> Stateful<Div> {
    row()
        .id(id.into())
        .flex_none()
        .gap(px(8.))
        .justify_center()
        .cursor_pointer()
        .rounded(px(8.))
        .px(px(14.))
        .h(px(36.))
        .border_1()
        .border_color(rgb(if primary { 0xe76a30 } else { 0x3c3c3a }))
        .bg(rgb(if primary { 0xe76a30 } else { 0x272727 }))
        .text_color(rgb(if primary { 0xffffff } else { 0xe4e4e2 }))
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .hover(move |s| s.bg(rgb(if primary { 0xf07942 } else { 0x343434 })))
        .tab_index(0)
        .focus_visible(|s| s.border_color(rgb(0xe76a30)))
        .on_click(cx.listener(move |this, _, w, cx| {
            click(this, w, cx);
            cx.notify();
        }))
        .child(text.into())
}
