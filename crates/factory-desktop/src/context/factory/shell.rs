use super::*;
use std::time::Duration;

const NAV: [(Page, &str, &str, &str); 6] = [
    (Page::Overview, "Overview", "chart-bar", "chart-bar-fill"),
    (Page::Runs, "Runs", "lightning", "lightning-fill"),
    (
        Page::Workflows,
        "Workflows",
        "git-branch",
        "git-branch-fill",
    ),
    (Page::Sources, "Sources", "plugs", "plugs-fill"),
    (Page::Notifications, "Notifications", "bell", "bell-fill"),
    (Page::Settings, "Settings", "gear", "gear-fill"),
];
fn dot(online: bool) -> Div {
    div()
        .size(px(7.))
        .rounded_full()
        .bg(rgb(if online { 0x94b894 } else { 0x9a9a8d }))
}
fn nav_item(id: &'static str) -> Stateful<Div> {
    row()
        .id(id)
        .w_full()
        .h(px(48.))
        .flex_none()
        .px(px(16.))
        .gap(px(12.))
        .rounded(px(8.))
        .cursor_pointer()
        .text_color(rgb(0xa3a69f))
        .hover(|s| s.bg(rgb(0x272727)).text_color(rgb(0xf2f2ed)))
        .tab_index(0)
        .focus_visible(|s| s.bg(rgb(0x383838)))
}

impl Desktop {
    fn sidebar(&self, narrow: bool, cx: &mut Context<Self>) -> Div {
        let running = self.snapshot["service"]["running"]
            .as_bool()
            .unwrap_or(false);
        let count = self.snapshot["metrics"]["running"].as_u64().unwrap_or(0)
            + self.snapshot["metrics"]["queued"].as_u64().unwrap_or(0);
        let mut sidebar = col()
            .flex_none()
            .w(px(if narrow { 192. } else { 224. }))
            .h_full()
            .bg(rgb(0x1f1f1f))
            .border_r_1()
            .border_color(rgb(0x313131))
            .pt(px(32.))
            .px(px(16.))
            .pb(px(16.))
            .child(
                row()
                    .px(px(8.))
                    .gap(px(12.))
                    .mb(px(40.))
                    .child(img("logo.png").size(px(40.)).flex_none().rounded(px(8.)))
                    .child(
                        col()
                            .child(
                                label("AI Factory")
                                    .text_color(rgb(0xf6f6f1))
                                    .text_size(px(18.))
                                    .line_height(px(28.))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(
                                muted("Ideas into production")
                                    .text_size(px(if narrow { 10. } else { 12. }))
                                    .line_height(px(16.)),
                            ),
                    ),
            )
            .child(
                muted("WORKSPACE")
                    .px(px(16.))
                    .line_height(px(16.))
                    .mb(px(16.)),
            );
        for (page, name, regular, fill) in NAV {
            let active = self.page == page;
            sidebar = sidebar.child(
                nav_item(name)
                    .mb(px(8.))
                    .when(active, |s| s.bg(rgb(0x313131)).text_color(rgb(0xf7f7f2)))
                    .child(icon(
                        if active { fill } else { regular },
                        20.,
                        if active { 0xf07942 } else { 0xa3a69f },
                    ))
                    .child(name)
                    .when(page == Page::Runs && count > 0, |s| {
                        s.child(
                            label(count.to_string())
                                .ml_auto()
                                .bg(rgb(0xe76a30))
                                .text_color(rgb(0xffffff))
                                .px(px(4.))
                                .rounded(px(4.)),
                        )
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.navigate(page, cx))),
            );
        }
        sidebar
            .child(div().flex_1())
            .child(
                row()
                    .gap(px(12.))
                    .mx(px(8.))
                    .my(px(20.))
                    .child(dot(running))
                    .child(
                        col()
                            .gap(px(4.))
                            .child(
                                label(if running {
                                    "Engine running"
                                } else if self.snapshot.is_null() {
                                    "Engine starting"
                                } else {
                                    "Engine stopped"
                                })
                                .font_weight(FontWeight::MEDIUM)
                                .text_size(px(12.)),
                            )
                            .child(muted("Everything on your device").text_size(px(if narrow {
                                10.
                            } else {
                                12.
                            }))),
                    ),
            )
            .child(
                nav_item("usage")
                    .child(icon("chart-bar", 20., 0xa3a69f))
                    .child("View Usage")
                    .on_click(cx.listener(|this, _, _, cx| this.open_usage(cx))),
            )
            .child(
                row()
                    .justify_between()
                    .mt(px(16.))
                    .pt(px(16.))
                    .px(px(8.))
                    .border_t_1()
                    .border_color(rgb(0x333333))
                    .child(muted("LOCAL FIRST"))
                    .child(muted(concat!("v", env!("CARGO_PKG_VERSION")))),
            )
    }
    fn sync(&mut self, cx: &mut Context<Self>) {
        if self.polling || self.snapshot["service"]["polling"] == true {
            return;
        }
        self.polling = true;
        let f = self.factory.clone();
        self.task(cx, async move { f.poll_now().await }, |this, result, cx| {
            this.polling = false;
            if let Err(e) = result {
                this.notice = format!("Source sync failed. {e:#}");
            }
            this.refresh(cx);
        });
    }
}
impl Render for Desktop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = window.viewport_size().width;
        let narrow = width <= px(1200.);
        let padding = px(if narrow {
            32.
        } else if width >= px(1600.) {
            48.
        } else {
            40.
        });
        let name = NAV.iter().find(|item| item.0 == self.page).unwrap().1;
        let syncing = self.polling || self.snapshot["service"]["polling"] == true;
        let bar = row()
            .h(px(72.))
            .flex_none()
            .px(padding)
            .gap(px(12.))
            .bg(rgb(0x1f1f1f))
            .border_b_1()
            .border_color(rgb(0x313131))
            .child(icon("factory", 16., 0x737371))
            .child(muted("Factory"))
            .child(muted("/"))
            .child(muted(name).text_color(rgb(0xc2c2c0)))
            .child(div().flex_1())
            .child(dot(true))
            .child(muted("Local connection").mr(px(12.)))
            .child(
                button("sync", "", false, cx, |this, _, cx| this.sync(cx))
                    .h(px(32.))
                    .bg(rgb(0x1f1f1f))
                    .child(
                        icon("arrow-clockwise", 15., 0xb1b1af).when(syncing, |icon| {
                            icon.with_timed_transformation(TimedTransformation::rotation(
                                Duration::from_millis(1200),
                                Transformation::default(),
                            ))
                        }),
                    )
                    .child(if syncing { "Syncing…" } else { "Sync now" }),
            );
        let mut content = col().w_full().p(padding).gap(px(16.)).flex_none();
        let loading = self.snapshot.is_null() || self.settings.is_null();
        if !self.notice.is_empty() {
            content = content.child(
                panel()
                    .flex_row()
                    .items_center()
                    .p(px(12.))
                    .gap(px(8.))
                    .child(label(self.notice.clone()).flex_1())
                    .when(loading, |s| {
                        s.child(button("retry-load", "Retry", false, cx, |this, _, cx| {
                            this.notice.clear();
                            this.reload_settings(cx);
                            this.refresh(cx);
                        }))
                    })
                    .child(button("dismiss", "×", false, cx, |this, _, _| {
                        this.notice.clear()
                    })),
            );
        }
        if let Some(error) = self.snapshot["service"]["last_error"]
            .as_str()
            .filter(|s| !s.is_empty())
        {
            content = content.child(
                panel()
                    .p(px(12.))
                    .child(format!("Factory reported a problem. {error}")),
            );
        }
        let body = if loading {
            muted("Loading…").into_any_element()
        } else {
            match self.page {
                Page::Overview => self.overview(window, cx),
                Page::Runs => self.runs(window, cx),
                Page::Workflows => self.workflows(window, cx),
                _ => self.settings_page(window, cx),
            }
        };
        let mut root = row()
            .relative()
            .track_focus(&self.focus)
            .size_full()
            .bg(rgb(0x181818))
            .text_color(rgb(0xe4e4e2))
            .font_family("Geist")
            .text_size(px(14.))
            .line_height(px(20.))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" && !this.dismiss_preferences(cx) {
                    this.pending = None;
                    cx.notify();
                }
            }))
            .child(self.sidebar(narrow, cx))
            .child(
                col().flex_1().min_w_0().h_full().child(bar).child(
                    div()
                        .id(("content", self.page as usize))
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(content.child(body)),
                ),
            );
        if let Some(dialog) = self.usage_dialog(window, cx) {
            root = root.child(dialog);
        }
        if let Some(next) = self.pending {
            root = root.child(
                row()
                    .absolute()
                    .inset_0()
                    .bg(rgba(0x000000aa))
                    .justify_center()
                    .occlude()
                    .child(
                        panel()
                            .p(px(24.))
                            .w(px(440.))
                            .gap(px(20.))
                            .child(
                                label("Discard unsaved changes?")
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(muted("Your changes will be lost if you leave this page."))
                            .child(
                                row()
                                    .justify_end()
                                    .gap(px(10.))
                                    .child(button(
                                        "stay",
                                        "Keep editing",
                                        false,
                                        cx,
                                        |this, _, _| this.pending = None,
                                    ))
                                    .child(button(
                                        "discard-changes",
                                        "Discard changes",
                                        true,
                                        cx,
                                        move |this, _, cx| {
                                            this.pending = None;
                                            this.discard(cx);
                                            this.navigate(next, cx);
                                        },
                                    )),
                            ),
                    ),
            );
        }
        root
    }
}

#[cfg(all(feature = "visual-tests", debug_assertions, target_os = "macos"))]
impl Desktop {
    pub(crate) fn set_syncing_for_test(
        &mut self,
        manual: bool,
        automatic: bool,
        cx: &mut Context<Self>,
    ) {
        self.polling = manual;
        self.snapshot["service"]["polling"] = json!(automatic);
        cx.notify();
    }

    pub(crate) fn edit_command(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.inputs["command-codex"].update(cx, |field, cx| {
            field.replace_all("fixture-codex", window, cx)
        });
    }

    pub(crate) fn check_draft(&mut self, cx: &mut Context<Self>) {
        assert!(self.dirty);
        assert_eq!(self.settings["commands"]["codex"], "fixture-codex");
        self.navigate(Page::Overview, cx);
        assert!(self.pending == Some(Page::Overview) && self.page == Page::Settings);
        self.pending = None;
        self.discard(cx);
        assert_eq!(self.settings, self.saved);
        assert!(!self.dirty);
    }

    pub(crate) fn focus_field(&self, window: &mut Window, cx: &mut Context<Self>) {
        let input = &self.inputs["command-codex"];
        input.update(cx, |field, cx| field.focus(window, cx));
        assert!(input.read(cx).focus_handle(cx).is_focused(window));
    }
    pub(crate) fn visit(&mut self, index: usize, cx: &mut Context<Self>) {
        assert!(
            !self.settings.is_null() && !self.snapshot.is_null(),
            "{}",
            self.notice
        );
        self.dismiss_preferences(cx);
        self.navigate(NAV[index].0, cx);
    }
}
