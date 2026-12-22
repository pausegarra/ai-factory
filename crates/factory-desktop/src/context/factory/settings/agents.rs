use super::*;

fn account_name(account: &AgentAccount) -> String {
    match &account.email {
        Some(mail) => format!("{} ({mail})", account.label),
        None => account.label.clone(),
    }
}

impl Desktop {
    pub(super) fn load_accounts(&mut self, cx: &mut Context<Self>) {
        if self.preferences.loading || self.preferences.mutating {
            return;
        }
        self.preferences.loading = true;
        let request = uuid::Uuid::new_v4();
        self.preferences.request = request;
        let factory = self.factory.clone();
        self.task(
            cx,
            async move { tokio::task::spawn_blocking(move || factory.agent_accounts()).await? },
            move |this, result, cx| {
                if this.preferences.request != request {
                    return;
                }
                this.preferences.loading = false;
                match result {
                    Ok(accounts) => {
                        let pending = accounts.iter().any(|a| a.status == "pending");
                        this.preferences.accounts = accounts;
                        if pending {
                            this.task(
                                cx,
                                async {
                                    tokio::time::sleep(std::time::Duration::from_millis(1500))
                                        .await;
                                    Ok(())
                                },
                                move |this, _, cx| {
                                    if this.preferences.request == request
                                        && matches!(this.page, Page::Settings)
                                        && this.preferences.agents
                                        && this
                                            .preferences
                                            .accounts
                                            .iter()
                                            .any(|a| a.status == "pending")
                                    {
                                        this.load_accounts(cx);
                                    }
                                },
                            );
                        }
                    }
                    Err(error) => this.notice = format!("Could not load Codex accounts. {error}"),
                }
                cx.notify();
            },
        );
        cx.notify();
    }

    fn add_account(&mut self, cx: &mut Context<Self>) {
        let name = self.preferences.account_label.trim().to_owned();
        if self.busy || self.preferences.mutating || self.preferences.loading || name.is_empty() {
            return;
        }
        self.preferences.mutating = true;
        self.busy = true;
        let factory = self.factory.clone();
        self.task(
            cx,
            async move {
                let login = factory.start_codex_login(name).await?;
                let url = factory.codex_login_url(&login.account.id)?;
                Ok(open::that(url).is_ok())
            },
            |this, result, cx| {
                this.preferences.mutating = false;
                this.busy = false;
                match result {
                    Ok(opened) => {
                        this.preferences.account_label.clear();
                        this.clear_inputs();
                        if !opened {
                            this.notice = "Could not continue Codex sign-in.".into();
                        }
                    }
                    Err(error) => this.notice = format!("Could not add Codex account. {error}"),
                }
                this.load_accounts(cx);
            },
        );
        cx.notify();
    }

    fn remove_account(&mut self, id: String, cx: &mut Context<Self>) {
        if self.busy || self.preferences.mutating || self.preferences.loading {
            return;
        }
        self.preferences.mutating = true;
        self.busy = true;
        let factory = self.factory.clone();
        self.task(
            cx,
            async move {
                factory.remove_agent_account(&id).await?;
                Ok(id)
            },
            |this, result, cx| {
                this.preferences.mutating = false;
                this.busy = false;
                match result {
                    Ok(id) => {
                        if let Some(bindings) = this.settings["codex_bindings"].as_object_mut() {
                            bindings.retain(|_, v| v.as_str() != Some(id.as_str()));
                        }
                        if let Some(bindings) = this.saved["codex_bindings"].as_object_mut() {
                            bindings.retain(|_, v| v.as_str() != Some(id.as_str()));
                        }
                        this.dirty = this.settings != this.saved;
                        if !this.dirty {
                            this.reload_settings(cx);
                        }
                    }
                    Err(error) => this.notice = format!("Could not remove Codex account. {error}"),
                }
                this.load_accounts(cx);
            },
        );
        cx.notify();
    }

    fn binding_option(
        &self,
        id: &str,
        value: &str,
        name: String,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = id.to_owned();
        let value = value.to_owned();
        row()
            .id(SharedString::from(format!("bind-{id}-{value}")))
            .tab_index(0)
            .focus_visible(|d| d.bg(rgb(0x393937)))
            .cursor_pointer()
            .p(px(8.))
            .hover(|d| d.bg(rgb(0x393937)))
            .child(caption(name))
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.busy || this.preferences.mutating {
                    return;
                }
                if value.is_empty() {
                    if let Some(map) = this.settings["codex_bindings"].as_object_mut() {
                        map.remove(&id);
                    }
                } else {
                    this.settings["codex_bindings"][&id] = json!(value);
                }
                this.preferences.assignment = None;
                this.dirty = this.settings != this.saved;
                cx.notify();
            }))
    }

    pub(super) fn agents_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let locked = self.busy || self.preferences.mutating || self.preferences.loading;
        let mut section = card().child(
            intro(
                window,
                "robot",
                "Codex",
                "Connect Codex accounts with OAuth. Assign an account to each Source connector.",
            )
            .child(
                button(
                    "reload-accounts",
                    "Reload accounts",
                    false,
                    cx,
                    |this, _, cx| this.load_accounts(cx),
                )
                .when(locked, |d| d.opacity(0.45)),
            ),
        );
        let account_input = self.input(
            "codex-label",
            self.preferences.account_label.clone(),
            "Personal or work",
            false,
            false,
            window,
            cx,
            |this, v, cx| {
                this.preferences.account_label = v;
                cx.notify();
            },
        );
        section = section.child(
            row()
                .gap(px(12.))
                .child(
                    field(
                        "Account label",
                        account_input,
                        "Choose a name to distinguish your Codex accounts.",
                    )
                    .on_key_down(cx.listener(
                        |this, e: &KeyDownEvent, _, cx| {
                            if e.keystroke.key == "enter" {
                                this.add_account(cx);
                            }
                        },
                    )),
                )
                .child(
                    button(
                        "add-account",
                        if self.preferences.mutating {
                            "Working…"
                        } else {
                            "＋  Add Codex account"
                        },
                        false,
                        cx,
                        |this, _, cx| this.add_account(cx),
                    )
                    .when(
                        locked || self.preferences.account_label.trim().is_empty(),
                        |d| d.opacity(0.45),
                    ),
                ),
        );
        let mut accounts = col().gap(px(12.));
        if self.preferences.accounts.is_empty() {
            accounts = accounts.child(if self.preferences.loading {
                note("Loading Codex accounts…")
            } else {
                intro(
                    window,
                    "robot",
                    "No Codex accounts yet",
                    "Add an account, then finish sign-in in your browser.",
                )
                .p(px(24.))
                .border_1()
                .border_color(rgb(0x393937))
                .rounded(px(6.))
            });
        }
        for account in &self.preferences.accounts {
            let pending = account.status == "pending";
            let (status, color) = match account.status.as_str() {
                "ready" => ("Ready", 0x8dbb8b),
                "pending" => ("Pending", 0xe7b56b),
                _ => ("Failed", 0xdb8279),
            };
            let id = account.id.clone();
            let remove_id = id.clone();
            accounts=accounts.child(row().p(px(16.)).border_1().border_color(rgb(0x393937)).rounded(px(6.)).gap(px(16.))
                .child(col().flex_1().child(label(account.label.clone())).children(account.email.clone().map(note))
                    .when(pending,|d|d.child(note("Complete sign-in in your browser. Status updates automatically.")))
                    .children(account.error.clone().map(|e|note(e).text_color(rgb(0xdb8279)))))
                .child(note(format!("●  {status}")).text_color(rgb(color)))
                .when(pending,|d|d.child(button(format!("resume-{id}"),"Continue sign-in",false,cx,move|this,_,cx|{
                    if this.busy||this.preferences.mutating{return;}
                    let factory=this.factory.clone();
                    let id=id.clone();
                    this.task(cx,async move {open::that(factory.codex_login_url(&id)?)?;Ok(())},|this,result,cx|{
                        if result.is_err(){this.notice="Could not continue Codex sign-in.".into();cx.notify();}
                    });
                })))
                .child(row().id(SharedString::from(format!("remove-{remove_id}"))).cursor_pointer().p(px(8.)).child(icon("trash",18.,0xdb8279))
                    .on_click(cx.listener(move|this,_,_,cx|this.remove_account(remove_id.clone(),cx))).when(locked,|d|d.opacity(0.45))));
        }
        section = section.child(accounts);
        let mut bindings=col().gap(px(12.)).child(label("Source connector assignments")).child(note("Unassigned source connectors block Codex steps. Assignments apply after Save changes."));
        let sources = self.settings["source_connectors"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        if sources.is_empty() {
            bindings = bindings.child(note(
                "Add a GitHub Issues connector in Sources to assign Codex accounts.",
            ));
        }
        let ready = self
            .preferences
            .accounts
            .iter()
            .filter(|a| a.status == "ready")
            .collect::<Vec<_>>();
        for pair in sources.chunks(2) {
            let mut line = row().items_start().gap(px(16.));
            for source in pair {
                let id = value_text(&source["id"]);
                let selected = value_text(&self.settings["codex_bindings"][&id]);
                let account = ready.iter().find(|a| a.id == selected);
                let unassigned = "Unassigned · blocks Codex";
                let title = if selected.is_empty() {
                    unassigned.into()
                } else {
                    account
                        .map(|a| account_name(a))
                        .unwrap_or_else(|| "Unavailable account".into())
                };
                let hint = if !selected.is_empty() && account.is_none() {
                    "Selected account is not ready. Codex steps are blocked."
                } else {
                    ""
                };
                let target = id.clone();
                let mut control = col()
                    .bg(rgb(0x272727))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(rgb(0x3a3a38))
                    .child(
                        row()
                            .id(SharedString::from(format!("binding-{id}")))
                            .tab_index(0)
                            .focus_visible(|d| d.bg(rgb(0x393937)))
                            .cursor_pointer()
                            .px(px(12.))
                            .py(px(8.))
                            .justify_between()
                            .child(caption(title))
                            .child(icon("caret-down", 14., 0xc9c9c7))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if locked {
                                    return;
                                }
                                this.preferences.assignment =
                                    (this.preferences.assignment.as_ref() != Some(&target))
                                        .then(|| target.clone());
                                cx.notify();
                            })),
                    );
                if self.preferences.assignment.as_ref() == Some(&id) {
                    control =
                        control.child(self.binding_option(&id, "", unassigned.to_owned(), cx));
                    for account in &ready {
                        control = control.child(self.binding_option(
                            &id,
                            &account.id,
                            account_name(account),
                            cx,
                        ));
                    }
                }
                line = line.child(field(
                    format!("Codex account for {}", source_label(source, sources)),
                    control,
                    hint,
                ));
            }
            if pair.len() == 1 {
                line = line.child(div().flex_1());
            }
            bindings = bindings.child(line);
        }
        if let Some(map) = self.settings["codex_bindings"].as_object() {
            for id in map
                .keys()
                .filter(|id| !sources.iter().any(|s| s["id"] == id.as_str()))
            {
                bindings = bindings.child(
                    row()
                        .justify_between()
                        .child(note(format!("Unavailable source: {id}")))
                        .child(self.binding_option(id, "", "Remove assignment".into(), cx)),
                );
            }
        }
        let mut body=col().gap(px(24.)).child(section.child(bindings).child(note("Account connections and removals take effect immediately. Credentials stay on this device and never appear here.")));
        for (name, description, hint) in [
            (
                "OpenCode",
                "Uses the account and provider configured in your OpenCode CLI.",
                "Manage OpenCode authentication in your terminal.",
            ),
            (
                "Antigravity",
                "Uses the Google account signed in to your Antigravity CLI.",
                "Run agy in your terminal to sign in or switch accounts.",
            ),
        ] {
            body = body.child(
                card()
                    .child(
                        intro(window, "terminal", name, description)
                            .child(disabled_text("Default CLI").py(px(4.))),
                    )
                    .child(note(hint)),
            );
        }
        body
    }
}
