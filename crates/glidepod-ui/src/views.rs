//! Compact macOS management views. Runtime capabilities are never inferred from preferences.
use super::*;
use crate::controls::{Switch, segmented};
use gpui_component::TitleBar;

// Keep the full runtime catalog available for widget/settings operations, while
// every library view and its search/counts use only user-facing installed apps.
fn is_library_app(app: &glidepod_runtime::guest::AndroidApp) -> bool {
    app.in_library()
}

impl Center {
    fn caption(&self, text: impl Into<SharedString>) -> Div {
        div()
            .text_size(px(12.))
            .line_height(px(17.))
            .text_color(rgb(palette(self.dark).muted))
            .child(text.into())
    }

    fn hint(&self, text: impl Into<SharedString>) -> Div {
        self.caption(text).pb(px(8.))
    }

    fn group(&self) -> Div {
        div().w_full()
    }

    fn card(&self) -> Div {
        let p = palette(self.dark);
        div()
            .w_full()
            .bg(rgb(p.panel))
            .border_1()
            .border_color(rgb(p.line))
            .rounded(px(12.))
            .overflow_hidden()
    }

    fn section(&self, title: &'static str, content: impl IntoElement) -> Div {
        self.card()
            .p(px(16.))
            .mb(px(16.))
            .child(
                div()
                    .mb(px(6.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(13.))
                    .line_height(px(16.))
                    .child(title),
            )
            .child(content)
    }

    fn row(&self, label: &'static str, control: impl IntoElement) -> Div {
        div()
            .py(px(10.))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_x(px(18.))
            .gap_y(px(8.))
            .child(
                div()
                    .flex_shrink_0()
                    .font_weight(FontWeight::NORMAL)
                    .child(label),
            )
            .child(control)
    }

    fn divider(&self) -> Div {
        div().h(px(1.)).bg(rgb(palette(self.dark).line))
    }

    fn empty(&self, icon: &str, title: &'static str, detail: &'static str) -> Div {
        let p = palette(self.dark);
        div()
            .w_full()
            .px(px(20.))
            .py(px(37.))
            .flex()
            .flex_col()
            .items_center()
            .when(!icon.is_empty(), |d| {
                d.child(symbol(icon).size(px(34.)).text_color(rgb(p.muted)))
            })
            .child(
                div()
                    .mt(px(15.))
                    .mb(px(8.))
                    .text_size(px(15.))
                    .line_height(px(20.))
                    .font_weight(FontWeight(550.))
                    .child(title),
            )
            .child(
                self.caption(detail)
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .mb(px(16.)),
            )
    }

    pub(super) fn visible_apps(&self) -> Vec<&glidepod_runtime::guest::AndroidApp> {
        let query = self.query.trim().to_lowercase();
        let recent = self.config.recent_apps();
        let mut apps = self
            .apps
            .iter()
            .filter(|a| is_library_app(a))
            .filter(|a| {
                if self.page == Page::Running {
                    return self.windows.contains_key(&a.package_id);
                }
                (a.label.to_lowercase().contains(&query)
                    || a.package_id.to_lowercase().contains(&query))
                    && (self.filter != 1 || a.game)
                    && (self.filter != 2 || recent.contains(&a.package_id))
            })
            .collect::<Vec<_>>();
        if self.page != Page::Running && self.filter == 2 {
            apps.sort_by_key(|a| recent.iter().position(|p| p == &a.package_id));
        }
        apps
    }

    fn apps(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.selected_app.is_some() {
            return self.app_information(cx);
        }
        let p = palette(self.dark);
        let apps = self.visible_apps();
        let running_page = self.page == Page::Running;
        let ready = matches!(self.runtime.vm, VmState::Running { .. });
        if running_page && apps.is_empty() {
            return self
                .card()
                .child(
                    self.empty(
                        "running",
                        "No apps running",
                        "Open an app from your library.",
                    )
                    .child(
                        button("open-library", "Open app library")
                            .primary()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.page = Page::Apps;
                                window.focus(&this.focus);
                                cx.notify();
                            })),
                    ),
                )
                .into_any_element();
        }
        let filters = segmented(self.dark).children(
            ["All apps", "Games", "Recent"]
                .into_iter()
                .enumerate()
                .map(|(i, label)| {
                    Button::new(("filter", i))
                        .label(label)
                        .segment(self.filter == i)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.filter = i;
                            cx.notify();
                        }))
                }),
        );
        let focused = self.search.focus_handle(cx).is_focused(window);
        let focus_color = p.accent;
        let search = div()
            .id("library-search")
            .w(px(if window.viewport_size().width <= px(980.) {
                225.
            } else {
                268.
            }))
            .h(px(34.))
            .min_w(px(150.))
            .flex()
            .items_center()
            .gap(px(7.))
            .pl(px(10.))
            .pr(px(8.))
            .border_1()
            .rounded(px(7.))
            .bg(rgb(p.panel))
            .border_color(rgb(if focused {
                focus_color
            } else {
                p.control_border
            }))
            .when(focused, |d| {
                d.shadow(vec![BoxShadow {
                    color: rgba((focus_color << 8) | 0x30).into(),
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(0.),
                    spread_radius: px(3.),
                }])
            })
            .when(!focused, |d| d.hover(|d| d.border_color(rgb(p.muted))))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.search.focus_handle(cx));
                }),
            )
            .child(symbol("search").size(px(15.)).text_color(rgb(p.muted)))
            .child(
                div().flex_1().min_w_0().flex().items_center().child(
                    Input::new(&self.search)
                        .appearance(false)
                        .cleanable(false)
                        .p_0()
                        .h(px(30.))
                        .text_size(px(12.))
                        // The editor sizes and paints its single line from this
                        // value. Match the field height for text, caret and placeholder.
                        .line_height(px(30.)),
                ),
            )
            .when(self.query.is_empty(), |d| {
                d.child(self.caption("⌘ K").text_size(px(10.)).flex_shrink_0())
            })
            .when(!self.query.is_empty(), |d| {
                d.child(
                    Button::new("clear-query")
                        .ghost()
                        .icon(Icon::default().path("icons/close.svg"))
                        .icon_size(px(15.))
                        .w(px(23.))
                        .h(px(24.))
                        .p_0()
                        .rounded(px(4.))
                        .tooltip("Clear search")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.search.update(cx, |state, cx| {
                                state.set_value("", window, cx);
                                state.focus(window, cx);
                            });
                        })),
                )
            });
        div()
            .flex()
            .flex_col()
            .when(!ready && !running_page, |d| {
                d.child(
                    self.card()
                        .p(px(14.))
                        .mb(px(16.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(div().font_weight(FontWeight::MEDIUM).child(
                                    match self.runtime.vm {
                                        VmState::MissingImage => "Set up your Android device",
                                        VmState::Starting { .. } => "Android is starting…",
                                        VmState::Stopping { .. } => "Android is stopping…",
                                        VmState::Failed { .. } => "Android needs attention",
                                        _ => "Android is stopped",
                                    },
                                ))
                                .child(self.caption(if self.runtime.active() {
                                    "Your apps will be available when Android is ready."
                                } else if self.runtime.configured {
                                    "Start Android to open your apps."
                                } else {
                                    "Set up Android to install and open apps."
                                })),
                        )
                        .child(
                            button(
                                "library-start",
                                if self.runtime.configured {
                                    "Start Android"
                                } else {
                                    "Set up Android…"
                                },
                            )
                            .primary()
                            .disabled(self.working || self.runtime.active())
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.runtime.configured {
                                    this.start_android(cx);
                                } else {
                                    this.page = Page::Android;
                                    cx.notify();
                                }
                            })),
                        ),
                )
            })
            .when(!running_page, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .mb(px(12.))
                        .child(filters)
                        .child(search),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(25.))
                    .mx(px(1.))
                    .mb(px(10.))
                    .child(self.caption(format!(
                        "{} {}{}",
                        apps.len(),
                        if apps.len() == 1 { "app" } else { "apps" },
                        if running_page {
                            " running"
                        } else if !self.query.trim().is_empty() {
                            " found"
                        } else if self.filter == 2 {
                            " opened recently"
                        } else {
                            " installed"
                        }
                    )))
                    .child(
                        button("reload-apps", "Refresh")
                            .small()
                            .h(px(25.))
                            .px(px(4.))
                            .ghost()
                            .disabled(!ready || self.working)
                            .on_click(cx.listener(|this, _, _, cx| this.load_apps(cx))),
                    ),
            )
            .when(apps.is_empty(), |d| {
                d.child(
                    self.card().child(
                        self.empty(
                            "",
                            if running_page {
                                "No apps running"
                            } else if !self.query.trim().is_empty() {
                                "No matching apps"
                            } else if self.filter == 2 {
                                "No recent apps"
                            } else if self.filter == 1 {
                                "No games installed"
                            } else {
                                "No apps installed"
                            },
                            if running_page {
                                "Open an app from your library."
                            } else if !self.query.trim().is_empty() {
                                "Try an app name or package name."
                            } else if self.filter == 2 {
                                "Apps you open appear here."
                            } else {
                                "Install an APK to get started."
                            },
                        )
                        .when(!self.query.is_empty(), |d| {
                            d.child(button("empty-clear-search", "Clear search").on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.search.update(cx, |state, cx| {
                                        state.set_value("", window, cx);
                                        state.focus(window, cx);
                                    });
                                }),
                            ))
                        }),
                    ),
                )
            })
            .when(!apps.is_empty(), |d| {
                d.child(
                    self.card()
                        .children(apps.into_iter().enumerate().map(|(i, app)| {
                            let package = app.package_id.clone();
                            let info = package.clone();
                            let close = package.clone();
                            let running = self.windows.contains_key(&package);
                            div()
                                .when(i > 0, |d| d.border_t_1().border_color(rgb(p.line)))
                                .flex()
                                .items_center()
                                .gap(px(13.))
                                .px(px(15.))
                                .py(px(12.))
                                .min_h(px(64.))
                                .child(
                                    div()
                                        .size(px(37.))
                                        .flex_shrink_0()
                                        .rounded(px(10.))
                                        .overflow_hidden()
                                        .children(
                                            app.icon_path.clone().map(|path| img(path).size_full()),
                                        )
                                        .when(app.icon_path.is_none(), |d| {
                                            d.child(symbol("apps").size(px(30.)))
                                        }),
                                )
                                .child(
                                    div().flex_1().min_w_0().child(
                                        div()
                                            .line_height(px(18.))
                                            .font_weight(FontWeight(550.))
                                            .text_ellipsis()
                                            .child(app.label.clone()),
                                    ),
                                )
                                .child(
                                    self.caption(if running {
                                        "Running".into()
                                    } else {
                                        app.version.clone()
                                    })
                                    .w(px(82.))
                                    .text_ellipsis(),
                                )
                                .child(
                                    Button::new(("open-app", i))
                                        .label(if running { "Focus" } else { "Open" })
                                        .small()
                                        .w(px(57.))
                                        .h(px(28.))
                                        .disabled(!ready || self.working)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.open_app(package.clone(), cx)
                                        })),
                                )
                                .when(running_page, |d| {
                                    d.child(
                                        Button::new(("close-app", i))
                                            .label("Close window")
                                            .small()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(handle) = this.windows.remove(&close) {
                                                    let _ = handle
                                                        .update(cx, |_, w, _| w.remove_window());
                                                }
                                                cx.notify();
                                            })),
                                    )
                                })
                                .child(
                                    Button::new(("app-info", i))
                                        .icon(Icon::default().path("icons/more.svg"))
                                        .icon_size(px(17.))
                                        .tooltip(format!("Details for {}", app.label))
                                        .small()
                                        .ghost()
                                        .w(px(25.))
                                        .h(px(28.))
                                        .disabled(!ready || self.working)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.load_details(info.clone(), cx)
                                        })),
                                )
                        })),
                )
            })
            .when(!running_page, |d| {
                d.child(
                    div()
                        .mt(px(12.))
                        .py(px(3.))
                        .px(px(1.))
                        .min_h(px(30.))
                        .flex()
                        .gap(px(8.))
                        .items_center()
                        .child(symbol("file").size(px(15.)).text_color(rgb(p.muted)))
                        .child(self.caption("Drop an APK to install.")),
                )
            })
            .into_any_element()
    }

    fn app_information(&self, cx: &mut Context<Self>) -> AnyElement {
        let package = self.selected_app.clone().unwrap();
        let refresh = package.clone();
        let settings = package.clone();
        let ready = matches!(self.runtime.vm, VmState::Running { .. }) && !self.working;
        let heading = div()
            .flex()
            .justify_between()
            .mb(px(18.))
            .child(
                button("back-apps", "‹ Apps")
                    .ghost()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.selected_app = None;
                        this.app_details = None;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(button("refresh-info", "Refresh").disabled(!ready).on_click(
                        cx.listener(move |this, _, _, cx| this.load_details(refresh.clone(), cx)),
                    ))
                    .child(
                        button("android-app-settings", "Android Settings…")
                            .disabled(!ready)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.android_settings(settings.clone(), cx)
                            })),
                    ),
            );
        let mut content = div().w_full().child(heading);
        let Some(d) = self.app_details.as_ref() else {
            return content
                .child(self.caption(if self.working {
                    "Loading app information…"
                } else {
                    "Start Android and refresh app information."
                }))
                .into_any_element();
        };
        let open = package.clone();
        let remove = package.clone();
        let launcher = self.apps.iter().find(|a| a.package_id == package).cloned();
        content = content
            .child(
                div()
                    .text_size(px(19.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(d.label.clone()),
            )
            .child(
                self.caption(format!("{} · {}", d.package_id, d.version))
                    .mb(px(16.)),
            );
        content = content.child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .mb(px(18.))
                .child(
                    button("info-open", "Open app")
                        .primary()
                        .disabled(!ready)
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.open_app(open.clone(), cx)),
                        ),
                )
                .children(launcher.map(|app| {
                    button("info-launcher", "Show in Finder")
                        .disabled(self.working)
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.add_launcher(app.clone(), cx)),
                        )
                }))
                .when(!d.system, |v| {
                    v.child(
                        button("info-remove", "Uninstall…")
                            .disabled(!ready)
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.remove_app(remove.clone(), w, cx)
                            })),
                    )
                }),
        );
        let background_package = package.clone();
        content = content.child(
            self.section(
                "Background",
                self.group()
                    .child(
                        self.row(
                            "Keep Android running",
                            Switch::new("app-background")
                                .checked(self.config.background_apps.contains(&package))
                                .on_click(cx.listener(move |this, enabled, _, cx| {
                                    let package = background_package.clone();
                                    this.update_settings(
                                        |c| {
                                            c.background_apps.retain(|p| p != &package);
                                            if *enabled {
                                                c.background_apps.push(package);
                                            }
                                        },
                                        cx,
                                    );
                                })),
                        ),
                    )
                    .child(self.hint("Keep receiving messages after closing this app’s window.")),
            ),
        );
        let mutable = ready
            && !d.system
            && !d.shared_uid
            && !matches!(
                package.as_str(),
                "dev.glidepod.input" | "dev.glidepod.widgets" | "dev.glidepod.notifications"
            );
        let mut storage = self.group();
        if let Some(s) = &d.storage {
            for (label, value) in [
                ("App", s.app_bytes),
                ("User data", s.user_data_bytes()),
                ("Cache", s.cache_bytes),
                ("Total", s.total_bytes()),
            ] {
                storage = storage
                    .child(self.row(label, self.caption(super::management_ui::bytes(value))))
                    .child(self.divider());
            }
        } else {
            storage = storage.child(
                self.caption(
                    d.storage_error
                        .clone()
                        .unwrap_or_else(|| "Storage statistics unavailable".into()),
                )
                .pb(px(8.)),
            );
        }
        let cache = package.clone();
        let data = package.clone();
        storage = storage.child(
            div()
                .py(px(12.))
                .flex()
                .gap(px(8.))
                .child(
                    button("clear-app-cache", "Clear cache")
                        .disabled(!mutable)
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.clear_storage(
                                cache.clone(),
                                glidepod_runtime::management::ClearStorage::Cache,
                                w,
                                cx,
                            )
                        })),
                )
                .child(
                    button("clear-app-data", "Clear data…")
                        .disabled(!mutable)
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.clear_storage(
                                data.clone(),
                                glidepod_runtime::management::ClearStorage::Data,
                                w,
                                cx,
                            )
                        })),
                ),
        );
        content = content.child(self.section(
            "Storage",
            storage.child(self.hint("Clearing Android files does not shrink the Mac disk image.")),
        ));
        let permissions = self
            .group()
            .children(d.permissions.iter().enumerate().map(|(i, p)| {
                let package = package.clone();
                let permission = p.name.clone();
                let grant = !p.granted;
                div().when(i > 0, |v| v.child(self.divider())).child(
                    div()
                        .py(px(10.))
                        .flex()
                        .gap(px(12.))
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .child(p.label.clone())
                                .when(p.fixed, |v| v.child(self.caption("Managed by Android"))),
                        )
                        .child(
                            Button::new(("permission", i))
                                .label(if p.granted { "Allowed" } else { "Not allowed" })
                                .small()
                                .disabled(!mutable || p.fixed)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.change_permission(
                                        package.clone(),
                                        permission.clone(),
                                        grant,
                                        cx,
                                    )
                                })),
                        ),
                )
            }))
            .when(d.permissions.is_empty(), |v| {
                v.child(self.hint("No permissions requested."))
            });
        content.child(self.section("Permissions", permissions
            .child(self.hint("Camera and microphone are unavailable. Manage special access in Android Settings."))
            .when(d.shared_uid, |v| v.child(self.hint("Shared Android identity. Manage storage in Android Settings.")))))
            .into_any_element()
    }

    fn android(&self, cx: &mut Context<Self>) -> AnyElement {
        let settings = self.config.settings();
        let profiles = segmented(self.dark).children(
            [ProfileId::Personal, ProfileId::Developer]
                .into_iter()
                .enumerate()
                .map(|(i, profile)| {
                    Button::new(("profile", i))
                        .label(profile.label())
                        .small()
                        .disabled(self.runtime.active() || self.working)
                        .segment(self.config.active_profile == profile)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.update_settings(|c| c.active_profile = profile, cx)
                        }))
                }),
        );
        let max_manual_mib = ((self.host.memory_mib * 3 / 4) as u32).clamp(8192, 32768);
        let mut memory_choices: Vec<u32> = [2048, 4096, 6144, 8192, 12288, 16384, 24576, 32768]
            .into_iter()
            .filter(|&m| m <= max_manual_mib)
            .collect();
        if (2048..=32768).contains(&settings.memory_mib)
            && settings.memory_mib.is_multiple_of(1024)
            && !memory_choices.contains(&settings.memory_mib)
        {
            memory_choices.push(settings.memory_mib);
            memory_choices.sort_unstable();
        }
        let memory = segmented(self.dark).children(memory_choices.into_iter().map(|m| {
            Button::new(("memory", m as usize))
                .label(format!("{} GB", m / 1024))
                .small()
                .segment(
                    settings.memory_mode == glidepod_core::MemoryMode::Manual
                        && settings.memory_mib == m,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.update_settings(
                        |c| {
                            c.settings_mut().memory_mib = m;
                            c.settings_mut().memory_mode = glidepod_core::MemoryMode::Manual;
                        },
                        cx,
                    )
                }))
        }));
        let memory = div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .items_center()
            .child(
                button("memory-auto", "Automatic")
                    .segment(settings.memory_mode == glidepod_core::MemoryMode::Automatic)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.update_settings(
                            |c| c.settings_mut().memory_mode = glidepod_core::MemoryMode::Automatic,
                            cx,
                        )
                    })),
            )
            .child(memory);
        let max_ui_cpus = self.host.logical_cpus.clamp(8, 32);
        let mut cpu_choices: Vec<u16> = [2, 4, 6, 8, 12, 16, 24, 32]
            .into_iter()
            .filter(|&n| n <= max_ui_cpus)
            .collect();
        if (1..=32).contains(&settings.vcpus) && !cpu_choices.contains(&settings.vcpus) {
            cpu_choices.push(settings.vcpus);
            cpu_choices.sort_unstable();
        }
        let cpus = segmented(self.dark).children(cpu_choices.into_iter().map(|n| {
            Button::new(("cpus", n as usize))
                .label(n.to_string())
                .small()
                .segment(settings.vcpus == n)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.update_settings(|c| c.settings_mut().vcpus = n, cx)
                }))
        }));
        let runtime = self
            .group()
            .child(
                self.row(
                    "Status",
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(self.caption(self.runtime.label()))
                        .child(if self.runtime.active() {
                            button("stop-android", "Stop Android")
                                .disabled(
                                    self.working
                                        || matches!(self.runtime.vm, VmState::Stopping { .. }),
                                )
                                .on_click(cx.listener(|this, _, _, cx| this.stop_android(cx)))
                        } else {
                            button("start-android", "Start Android")
                                .primary()
                                .disabled(
                                    self.working
                                        || !self.runtime.configured
                                        || self.config.active_profile != ProfileId::Developer,
                                )
                                .on_click(cx.listener(|this, _, _, cx| this.start_android(cx)))
                        }),
                ),
            )
            .child(self.divider())
            .child(
                self.row(
                    "Runtime",
                    button(
                        "register-runtime",
                        if self.runtime.configured {
                            "Replace runtime…"
                        } else {
                            "Register runtime…"
                        },
                    )
                    .disabled(self.working || self.runtime.active())
                    .on_click(cx.listener(|this, _, _, cx| this.choose_runtime(cx))),
                ),
            )
            .child(self.divider())
            .child(
                self.row(
                    "Image",
                    button("verify-image", "Verify image…")
                        .disabled(self.working)
                        .on_click(cx.listener(|this, _, _, cx| this.choose_image(cx))),
                ),
            );
        let resources = self
            .group()
            .child(self.row("Profile", profiles))
            .child(self.divider())
            .child(self.row("Memory", memory))
            .child(self.hint("Automatic returns unused memory to your Mac."))
            .child(self.divider())
            .child(self.row("Processors", cpus))
            .child(self.hint("Saved per profile. Changes apply at the next start."));
        div()
            .w_full()
            .child(self.section(
                "Runtime",
                runtime.when(!self.runtime.message.is_empty(), |d| {
                    d.child(self.hint(self.runtime.message.clone()))
                }),
            ))
            .child(
                self.section(
                    "Storage",
                    self.group()
                        .child(
                            self.row(
                                "Android data volume",
                                button("refresh-storage", "Refresh")
                                    .disabled(
                                        self.working
                                            || !matches!(self.runtime.vm, VmState::Running { .. }),
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| this.load_storage(cx))),
                            ),
                        )
                        .children(self.storage.as_ref().map(|s| {
                            self.hint(format!(
                                "{} available of {}",
                                super::management_ui::bytes(s.available_bytes),
                                super::management_ui::bytes(s.total_bytes)
                            ))
                        })),
                ),
            )
            .child(self.section("Resources", resources))
            .child(
                self.section(
                    "Developer access",
                    self.group()
                        .child(self.row(
                            "Guest root",
                            self.caption(if self.runtime.effective_root {
                                "Verified"
                            } else if self.runtime.active() {
                                "Waiting for verification"
                            } else {
                                "Included in this image"
                            }),
                        ))
                        .child(self.divider())
                        .child(
                            self.row(
                                "CLI root shortcut",
                                button(
                                    "root-commands",
                                    if self.config.developer.root_requested {
                                        "Enabled"
                                    } else {
                                        "Disabled"
                                    },
                                )
                                .disabled(self.config.active_profile != ProfileId::Developer)
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.update_settings(
                                            |c| {
                                                c.developer.root_requested =
                                                    !c.developer.root_requested
                                            },
                                            cx,
                                        )
                                    },
                                )),
                            ),
                        )
                        .child(self.hint(
                            "Applies to Android only. Disabling the shortcut does not remove root.",
                        )),
                ),
            )
            .into_any_element()
    }

    fn graphics(&self, cx: &mut Context<Self>) -> AnyElement {
        let device = self.host.metal_device.as_deref().unwrap_or("Unavailable");
        let host = self
            .group()
            .child(self.row("GPU", self.caption(device.to_owned())))
            .child(self.divider())
            .child(self.row(
                "Hardware virtualization",
                self.caption(if self.host.hypervisor_supported {
                    "Available"
                } else {
                    "Unavailable"
                }),
            ))
            .child(self.divider())
            .child(
                self.row(
                    "Host checks",
                    button(
                        "probe-host",
                        if self.working {
                            "Checking…"
                        } else {
                            "Run checks"
                        },
                    )
                    .disabled(self.working)
                    .on_click(cx.listener(|this, _, _, cx| this.probe(cx))),
                ),
            );
        let renderers = segmented(self.dark).children(
            [
                (Renderer::Automatic, "Automatic"),
                (Renderer::Metal, "Metal"),
                (Renderer::Software, "Software"),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (renderer, label))| {
                Button::new(("renderer", i))
                    .label(label)
                    .small()
                    .segment(self.config.settings().renderer == renderer)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.update_settings(|c| c.settings_mut().renderer = renderer, cx)
                    }))
            }),
        );
        let refresh_rates =
            segmented(self.dark).children([60, 90, 120].into_iter().enumerate().map(|(i, hz)| {
                Button::new(("refresh-rate", i))
                    .label(format!("{hz} Hz"))
                    .small()
                    .segment(self.config.settings().refresh_rate_hz == hz)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.update_settings(|c| c.settings_mut().refresh_rate_hz = hz, cx)
                    }))
            }));
        let live_refresh_rate = self
            .runtime
            .resources
            .as_ref()
            .filter(|_| matches!(self.runtime.vm, VmState::Running { .. }))
            .map(|r| format!("{} Hz", r.refresh_rate_hz))
            .unwrap_or_else(|| "Not running".into());
        let driver_rows = [
            glidepod_runtime::gpu::VulkanDriver::MoltenVk,
            glidepod_runtime::gpu::VulkanDriver::KosmicKrisp,
        ]
        .into_iter()
        .enumerate()
        .map(|(i, driver)| {
            let registered = self.gpus.renderers.iter().any(|r| r.driver == driver);
            let selected = self.gpus.selected_driver == Some(driver);
            div().when(i > 0, |d| d.child(self.divider())).child(
                self.row(
                    driver.label(),
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .when(registered, |d| {
                            d.child(
                                Button::new(("gpu-select", i))
                                    .label(if selected { "Selected" } else { "Use" })
                                    .small()
                                    .segment(selected)
                                    .disabled(
                                        self.working
                                            || self.runtime.active()
                                            || !registered
                                            || selected,
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.select_gpu(driver, cx)
                                    })),
                            )
                        })
                        .child(
                            Button::new(("gpu-register", i))
                                .label(if registered {
                                    "Replace…"
                                } else {
                                    "Register…"
                                })
                                .small()
                                .ghost()
                                .disabled(
                                    self.working || self.picking_file || self.runtime.active(),
                                )
                                .on_click(
                                    cx.listener(move |this, _, _, cx| this.choose_gpu(driver, cx)),
                                ),
                        ),
                ),
            )
        });
        let current_driver = if !matches!(self.runtime.vm, VmState::Running { .. }) {
            "Not running"
        } else if self.runtime.effective_renderer == Some(Renderer::Software) {
            "Software · SwiftShader"
        } else {
            self.runtime
                .vulkan_driver
                .map(|d| d.label())
                .unwrap_or("Metal · driver not reported")
        };
        let results = self.probes.as_ref().map(|report| {
            let rows = report.probes.iter().enumerate().map(|(i, result)| {
                div()
                    .when(i > 0, |d| d.child(self.divider()))
                    .child(
                        self.row(
                            if result.name == "hvf_arm64_execution" {
                                "ARM64 execution"
                            } else {
                                "Metal compute"
                            },
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(
                                    symbol(if result.passed { "check" } else { "close" })
                                        .size(px(13.))
                                        .text_color(rgb(palette(self.dark).accent)),
                                )
                                .child(if result.passed { "Passed" } else { "Failed" }),
                        ),
                    )
                    .when(self.show_diagnostics, |d| {
                        d.child(self.hint(result.detail.clone()))
                    })
            });
            self.section(
                "Results",
                div().child(self.group().children(rows)).child(
                    button(
                        "diagnostic-details",
                        if self.show_diagnostics {
                            "Hide details"
                        } else {
                            "Show details"
                        },
                    )
                    .ghost()
                    .mt(px(6.))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_diagnostics = !this.show_diagnostics;
                        cx.notify();
                    })),
                ),
            )
        });
        div().w_full()
            .child(self.section("This Mac", host)).children(results)
            .child(self.section("Rendering", self.group()
                .child(self.row("Renderer", renderers))
                .child(self.divider())
                .child(self.row("Refresh rate", refresh_rates))
                .when(matches!(self.runtime.vm, VmState::Running { .. }), |d| d.child(self.hint(format!("Running at {live_refresh_rate}"))))
                .child(self.hint("Applies at the next start. Automatic uses Software."))))
            .child(self.section("Vulkan driver", self.group()
                .child(self.row("Currently using", self.caption(current_driver)))
                .child(self.divider())
                .child(self.row("Next Metal start", self.caption(self.gpus.selected_driver.map(|d| d.label()).unwrap_or("Register a driver"))))
                .child(self.divider()).children(driver_rows)
                .child(self.hint("Used by Metal. Stop Android to change drivers."))
                .child(self.hint("KosmicKrisp requires Apple Silicon and macOS 26+."))))
            .child(self.section("Graphics checks",self.group()
                .child(self.row("Test API",div().flex().flex_wrap().gap(px(8.))
                    .child(button("benchmark-3d","GLES 2").disabled(self.working || !matches!(self.runtime.vm,VmState::Running{..})).on_click(cx.listener(|this,_,_,cx|this.run_benchmark(glidepod_runtime::benchmark::GraphicsApi::Gles,2,cx))))
                    .child(button("benchmark-gles3","GLES 3").disabled(self.working || !matches!(self.runtime.vm,VmState::Running{..})).on_click(cx.listener(|this,_,_,cx|this.run_benchmark(glidepod_runtime::benchmark::GraphicsApi::Gles,3,cx))))
                    .child(button("benchmark-vulkan","Vulkan").disabled(self.working || !matches!(self.runtime.vm,VmState::Running{..})).on_click(cx.listener(|this,_,_,cx|this.run_benchmark(glidepod_runtime::benchmark::GraphicsApi::Vulkan,2,cx))))))
                .children(self.benchmark.as_ref().map(|r|div()
                    .child(self.row("Last result", self.caption(format!("{:.1} fps · p95 {:.1} ms",r.mean_fps,r.frame_interval.p95_ms))))
                    .child(self.hint(if r.request.api == glidepod_runtime::benchmark::GraphicsApi::Vulkan {"Vulkan checks passed."} else if r.guest["gles3_probe"]["correctness"]["passed"] == true {"GLES 3 checks passed."} else if r.guest["gles3_probe"]["context_created"] == true {"GLES 3 available; correctness not verified."} else {"GLES 3 unavailable."}))
                    .when(self.show_diagnostics, |d| d.child(self.hint(format!("{:?} · {:?} · {} objects · {} samples · {} × {}",r.request.api,r.renderer,r.request.objects,r.request.samples,r.request.width,r.request.height))))
                    .child(button("benchmark-details", if self.show_diagnostics {"Hide details"} else {"Details"}).small().ghost().mb(px(8.))
                        .on_click(cx.listener(|this,_,_,cx| {this.show_diagnostics = !this.show_diagnostics; cx.notify();})))))
                .child(self.hint("Measures Android rendering, not Mac display FPS or game compatibility."))))
            .into_any_element()
    }

    fn settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let location_source = segmented(self.dark).children(
            [
                (glidepod_runtime::location::Source::Off, "Off"),
                (glidepod_runtime::location::Source::Host, "Follow Mac"),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (source, label))| {
                Button::new(("location-source", i))
                    .label(label)
                    .small()
                    .segment(self.config.location.source == source)
                    .disabled(self.working)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.update_settings(|c| c.location.source = source, cx)
                    }))
            }),
        );
        let network_modes = segmented(self.dark)
            .flex_shrink()
            .flex_wrap()
            .child(
                button("network-shared", "Shared with Mac")
                    .segment(self.config.network.mode == glidepod_runtime::network::Mode::Shared)
                    .disabled(self.working)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.update_settings(
                            |c| c.network.mode = glidepod_runtime::network::Mode::Shared,
                            cx,
                        )
                    })),
            )
            .children(
                self.bridge_interfaces
                    .iter()
                    .enumerate()
                    .map(|(i, interface)| {
                        let name = interface.clone();
                        Button::new(("network-bridge", i))
                            .label(format!("Bridge · {interface}"))
                            .segment(
                                self.config.network.mode
                                    == glidepod_runtime::network::Mode::Bridged
                                    && self.config.network.interface.as_ref() == Some(interface),
                            )
                            .disabled(self.working)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.update_settings(
                                    |c| {
                                        c.network.mode = glidepod_runtime::network::Mode::Bridged;
                                        c.network.interface = Some(name.clone());
                                    },
                                    cx,
                                )
                            }))
                    }),
            );
        let runtime_modes = segmented(self.dark).children(
            [
                (glidepod_core::RuntimeMode::Automatic, "Automatic"),
                (glidepod_core::RuntimeMode::Resident, "Always on"),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (mode, label))| {
                Button::new(("runtime-mode", i))
                    .label(label)
                    .small()
                    .segment(self.config.runtime_mode == mode)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.update_settings(|c| c.runtime_mode = mode, cx)
                    }))
            }),
        );
        let appearance = segmented(self.dark).children(
            [
                (None, "System"),
                (Some(false), "Light"),
                (Some(true), "Dark"),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (dark, label))| {
                Button::new(("appearance", i))
                    .label(label)
                    .small()
                    .segment(if self.config.follow_system_appearance {
                        dark.is_none()
                    } else {
                        dark == Some(self.config.dark_mode)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.update_settings(
                            |c| {
                                c.follow_system_appearance = dark.is_none();
                                if let Some(dark) = dark {
                                    c.dark_mode = dark;
                                }
                            },
                            cx,
                        );
                    }))
            }),
        );
        let general = self
            .group()
            .child(self.row("Appearance", appearance))
            .child(self.divider())
            .child(
                self.row(
                    "Android audio · next start",
                    Switch::new("audio-output")
                        .checked(self.config.audio_enabled)
                        .tooltip("Android audio")
                        .on_click(cx.listener(|this, value, _, cx| {
                            this.update_settings(|c| c.audio_enabled = *value, cx)
                        })),
                ),
            )
            .child(self.divider())
            .child(
                self.row(
                    "Local data",
                    button("show-data", "Show in Finder")
                        .on_click(cx.listener(|this, _, _, cx| cx.reveal_path(this.store.root()))),
                ),
            )
            .child(self.divider())
            .child(self.row(
                "Preferences",
                button("refresh-settings", "Reload").on_click(
                    cx.listener(|this, _, window, cx| this.refresh(&Refresh, window, cx)),
                ),
            ));
        div()
            .w_full()

            .child(self.section("General", general))
            .child(self.section("Location", self.group()
                .child(self.row("Source", location_source))
                .when(self.config.location.source == glidepod_runtime::location::Source::Host, |d| d.child(self.hint("Requires location permission on your Mac and in Android.")))
                .child(div().flex().flex_wrap().items_center().gap(px(8.)).pb(px(12.))
                    .child(Input::new(&self.location_latitude).w(px(140.)))
                    .child(Input::new(&self.location_longitude).w(px(140.)))
                    .child(button("location-virtual", "Use coordinates")
                        .segment(self.config.location.source == glidepod_runtime::location::Source::Virtual)
                        .disabled(self.working)
                        .on_click(cx.listener(|this, _, _, cx| {
                            let point = (|| -> anyhow::Result<glidepod_runtime::location::Point> {
                                let point = glidepod_runtime::location::Point {
                                    latitude: this.location_latitude.read(cx).value().trim().parse().map_err(|_| anyhow::anyhow!("Enter a valid latitude"))?,
                                    longitude: this.location_longitude.read(cx).value().trim().parse().map_err(|_| anyhow::anyhow!("Enter a valid longitude"))?,
                                    altitude: 0.0, accuracy: 10.0,
                                }; point.validate()?; Ok(point)
                            })();
                            match point {
                                Ok(point) => this.update_settings(|c| { c.location.source = glidepod_runtime::location::Source::Virtual; c.location.point = Some(point); }, cx),
                                Err(e) => { this.notice = Some(e.to_string()); cx.notify(); }
                            }
                        }))))
                .when(!self.location_message.is_empty(), |d| d.child(self.hint(self.location_message.clone())))))
            .child(self.section("Network", self.group()
                .child(self.row("Mode", network_modes))
                .children(self.runtime.effective_network.as_ref().filter(|_| matches!(self.runtime.vm, VmState::Running { .. })).map(|network| self.hint(
                    format!("Active: {}", if network.mode == glidepod_runtime::network::Mode::Shared { "Shared with Mac".into() } else { format!("Bridge · {}", network.interface.as_deref().unwrap_or("—")) }))))
                .when(!self.network_message.is_empty(), |d| d.child(self.hint(self.network_message.clone())))
                .child(self.hint("Applies at the next start. Bridge requires macOS network authorization."))
                .when(self.bridge_interfaces.is_empty(), |d| d.child(self.hint("No bridge interface available.")))))
            .child(self.section("Background runtime", self.group()
                .child(self.row("Android", runtime_modes))
                .child(self.hint(cx.global::<AppSession>().notifications.runtime.lock().unwrap().clone()))
                .child(self.hint(if self.config.runtime_mode == glidepod_core::RuntimeMode::Automatic {"Stops Android after 3 idle minutes unless an app or service needs it."} else {"Keeps Android running after all windows close."}))))
            .child(self.section("Built-in Android apps", self.group()
                .child(self.row("Minimal built-in apps", Switch::new("minimal-builtin-apps")
                    .checked(self.config.minimal_builtin_apps).disabled(self.working)
                    .tooltip("Disable Clock, Contacts, Phone, Messages, Calendar, Music and diagnostic apps. App data is kept.")
                    .on_click(cx.listener(|this,_,_,cx| { let minimal = !this.config.minimal_builtin_apps; this.update_settings(|c| c.minimal_builtin_apps = minimal, cx); }))))
                .child(self.hint("Disable unused built-in apps on next start. Data is kept; turn off to restore."))))
            .child(self.section("Google services",self.group()
                .child(self.row("Google Play services",self.caption(if self.google_enabled {"On"} else if self.google_installed {"Off · data kept"} else {"Not installed"})))
                .child(self.hint(if self.google_installed {"Turning off pauses Google notifications and keeps account data. Changes stop Android."} else {"Optional · 519 MiB from MindTheGapps · Developer profile. Setup stops Android."}))
                .child(div().flex().flex_wrap().gap(px(8.)).pb(px(8.))
                    .when(self.google_installed,|d| d.child(button("google-toggle", if self.google_enabled {"Turn off"} else {"Turn on"})
                        .disabled(self.working || self.google_recovery || self.config.active_profile!=ProfileId::Developer || !self.runtime.configured)
                        .on_click(cx.listener(|this,_,w,cx|this.manage_google(Some(if this.google_enabled {glidepod_runtime::google_apps::Action::Disable} else {glidepod_runtime::google_apps::Action::Enable}),w,cx)))))
                    .child(button("google-install",if self.google_installed{"Remove…"}else{"Install"})
                        .disabled(self.working || self.google_recovery || self.config.active_profile!=ProfileId::Developer || !self.runtime.configured)
                        .on_click(cx.listener(|this,_,w,cx|this.manage_google(Some(if this.google_installed{glidepod_runtime::google_apps::Action::Remove}else{glidepod_runtime::google_apps::Action::Install}),w,cx))))
                    .when(self.google_enabled,|d|d.child(button("google-open-store","Open Play Store").disabled(self.working || self.config.active_profile!=ProfileId::Developer).on_click(cx.listener(|this,_,_,cx|{
                        if matches!(this.runtime.vm,VmState::Running{..}) {this.open_app("com.android.vending".into(),cx);}else{this.pending_launch=Some("com.android.vending".into());this.start_android(cx);}
                    }))))
                    .when(self.google_recovery,|d|d.child(button("google-recover","Recover Android").disabled(self.working).on_click(cx.listener(|this,_,w,cx|this.manage_google(None,w,cx)))))
                    .when(cx.global::<AppSession>().google.lock().unwrap().busy,|d|d.child(button("google-cancel","Cancel").on_click(cx.listener(|this,_,_,cx|this.cancel_google(cx))))))))
            .child(self.section("Notifications",self.group()
                .child(self.row("Show on Mac",Switch::new("notification-forwarding").checked(self.config.notifications_enabled).tooltip("Android notifications")
                    .disabled(self.working || (!self.config.notifications_enabled && !matches!(self.runtime.vm,VmState::Running{..})))
                    .on_click(cx.listener(|this,_,_,cx|this.toggle_notifications(cx)))))
                .child(self.hint(cx.global::<AppSession>().notifications.status.lock().unwrap().clone()))
                .child(self.hint("Requires permission in Android and macOS. Private content stays hidden."))))
            .child(
                self.section(
                    "About",
                    self.group()
                        .child(self.row("GlidePod", self.caption("0.1.0 · Development")))
                        .child(self.divider())
                        .child(self.row("License", self.caption("Apache-2.0"))),
                ),
            )
            .into_any_element()
    }

    fn sidebar(&self, compact: bool, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = palette(self.dark);
        let rows = PAGES.into_iter().enumerate().map(|(i, page)| {
            div()
                .when(i == 0 || i == 3, |d| {
                    d.child(
                        self.caption(if i == 0 { "Library" } else { "Device" })
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .px(px(12.))
                            .mt(px(if i == 0 { 0. } else { 22. }))
                            .mb(px(6.)),
                    )
                })
                .child(
                    Button::new(("nav", i))
                        .label(page.label())
                        .icon(Icon::default().path(format!("icons/{}.svg", page.icon())))
                        .navigation(self.page == page)
                        .when(page == Page::Running, |b| {
                            b.badge(
                                self.apps
                                    .iter()
                                    .filter(|app| {
                                        is_library_app(app)
                                            && self.windows.contains_key(&app.package_id)
                                    })
                                    .count()
                                    .to_string(),
                            )
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.page = page;
                            this.selected_app = None;
                            this.app_details = None;
                            window.focus(&this.focus);
                            cx.notify();
                        })),
                )
        });
        div()
            .id("sidebar")
            .w(px(if compact { 174. } else { 202. }))
            .flex_shrink_0()
            .h_full()
            .bg(rgb(p.side))
            .border_r_1()
            .border_color(rgb(p.line))
            .flex()
            .flex_col()
            .px(px(12.))
            .pt(px(19.))
            .pb(px(12.))
            .child(TitleBar::new().h(px(11.)).pl_0().bg(rgb(p.side)).border_0())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .mt(px(30.))
                    .mb(px(24.))
                    .child(
                        img(ImageSource::Resource(Resource::Embedded(
                            crate::assets::sidebar_icon(self.dark, window.scale_factor()).into(),
                        )))
                        .size(px(28.)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("GlidePod"),
                            )
                            .child(
                                self.caption(self.config.active_profile.label())
                                    .text_size(px(11.)),
                            ),
                    ),
            )
            .child(div().flex().flex_col().gap(px(2.)).children(rows))
            .child(div().flex_1())
            .child(
                button(
                    "sidebar-status",
                    match self.runtime.vm {
                        VmState::Running { .. } => "Android running",
                        VmState::Starting { .. } => "Android starting…",
                        VmState::Stopping { .. } => "Android stopping…",
                        VmState::MissingImage => "Android not set up",
                        VmState::Failed { .. } => "Android needs attention",
                        VmState::Stopped => "Android stopped",
                    },
                )
                .ghost()
                .small()
                .w_full()
                .tooltip("Show Android status")
                .on_click(cx.listener(|this, _, window, cx| {
                    this.page = Page::Android;
                    this.selected_app = None;
                    window.focus(&this.focus);
                    cx.notify();
                })),
            )
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> TitleBar {
        let p = palette(self.dark);
        TitleBar::new()
            .h(px(64.))
            .bg(rgb(p.bg))
            .border_0()
            .px(px(24.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if self.page == Page::Running {
                                "Running apps"
                            } else {
                                self.page.label()
                            }),
                    )
                    .child(
                        button("open-apk", "Install APK…")
                            .icon(Icon::default().path("icons/plus.svg"))
                            .tooltip("Install an Android app (⌘O)")
                            .disabled(self.working || self.apk.is_some())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.choose_apk(&ChooseApk, window, cx)
                            })),
                    ),
            )
    }

    fn apk_sheet(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = palette(self.dark);
        let report = self.apk.as_ref().unwrap();
        let size = if report.bytes < 1024 * 1024 {
            format!("{:.1} KB", report.bytes as f64 / 1024.)
        } else {
            format!("{:.1} MB", report.bytes as f64 / 1_048_576.)
        };
        let metadata = self
            .group()
            .child(
                self.row(
                    "Version",
                    self.caption(
                        report
                            .manifest
                            .version_name
                            .clone()
                            .unwrap_or_else(|| "Not declared".into()),
                    ),
                ),
            )
            .child(self.divider())
            .child(self.row(
                "Architecture",
                self.caption(if report.native_abis.is_empty() {
                    "No native libraries".into()
                } else {
                    report.native_abis.join(", ")
                }),
            ))
            .child(self.divider())
            .child(
                self.row(
                    "Minimum Android API",
                    self.caption(
                        report
                            .manifest
                            .min_sdk
                            .map(|n| n.to_string())
                            .unwrap_or_else(|| "Not declared".into()),
                    ),
                ),
            )
            .child(self.divider())
            .child(self.row("Size", self.caption(size)));
        let buttons = div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .mt(px(18.))
            .child(
                button("close-apk", "Cancel")
                    .disabled(self.working)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.apk = None;
                        window.focus(&this.focus);
                        cx.notify();
                    })),
            )
            .child(
                button(
                    "apk-setup",
                    if self.working {
                        "Installing…"
                    } else if matches!(self.runtime.vm, VmState::Running { .. }) {
                        "Install"
                    } else {
                        "Set up Android…"
                    },
                )
                .disabled(self.working || !report.arm64_candidate)
                .primary()
                .on_click(cx.listener(|this, _, window, cx| {
                    if matches!(this.runtime.vm, VmState::Running { .. }) {
                        this.install_apk(cx);
                        return;
                    }
                    this.apk = None;
                    this.page = Page::Android;
                    window.focus(&this.focus);
                    cx.notify();
                })),
            );
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x00000032))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("apk-review")
                    .w(px(460.))
                    .max_h(px(550.))
                    .overflow_y_scroll()
                    .p(px(24.))
                    .rounded(px(16.))
                    .bg(rgb(p.panel))
                    .border_1()
                    .border_color(rgb(p.line))
                    .shadow_lg()
                    .child(
                        div()
                            .text_size(px(19.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .mb(px(18.))
                            .child("Review installation"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .child(symbol("file").size(px(28.)).text_color(rgb(p.accent)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(px(15.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(report.filename.clone()),
                                    )
                                    .child(
                                        self.caption(report.manifest.package_id.clone()).mt(px(5.)),
                                    ),
                            ),
                    )
                    .child(div().mt(px(20.)).child(metadata))
                    .when(!report.arm64_candidate, |d| {
                        d.child(
                            self.caption("This APK has no ARM64 native libraries.")
                                .mt(px(8.)),
                        )
                    })
                    .child(
                        self.caption("Updates keep app data. Android verifies the APK signature.")
                            .mt(px(14.)),
                    )
                    .children(
                        self.notice
                            .as_ref()
                            .map(|message| self.caption(message.clone()).mt(px(10.))),
                    )
                    .child(buttons),
            )
            .into_any_element()
    }
}

impl Render for Center {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if (self.page != Page::Apps || self.apk.is_some())
            && self.search.focus_handle(cx).is_focused(window)
        {
            window.focus(&self.focus);
        }
        let p = palette(self.dark);
        let compact = window.viewport_size().width <= px(980.);
        let content = match self.page {
            Page::Apps => self.apps(window, cx),
            Page::Android => self.android(cx),
            Page::Graphics => self.graphics(cx),
            Page::Settings => self.settings(cx),
            Page::Running => self.apps(window, cx),
            Page::Widgets => div()
                .child(
                    self.section(
                        "Android widgets",
                        self.group()
                            .child(
                                self.row(
                                    "Widget panel",
                                    button("open-widgets", "Open widgets")
                                        .disabled(
                                            self.working
                                                || !matches!(
                                                    self.runtime.vm,
                                                    VmState::Running { .. }
                                                ),
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.open_widgets(cx)),
                                        ),
                                ),
                            )
                            .child(self.hint("Android must stay running for live updates.")),
                    ),
                )
                .into_any_element(),
        };
        div()
            .id("glidepod-center")
            .key_context("GlidePod")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .flex()
            .font_family(".SystemUIFont")
            .text_size(px(13.))
            .line_height(px(19.))
            .text_color(rgb(p.text))
            .bg(rgb(p.bg))
            .on_action(cx.listener(Self::choose_apk))
            .on_action(cx.listener(|this, _: &ShowSettings, window, cx| {
                if this.apk.is_none() {
                    this.page = Page::Settings;
                    this.selected_app = None;
                    window.focus(&this.focus);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(Self::focus_search))
            .on_action(cx.listener(Self::clear_search))
            .on_action(cx.listener(Self::refresh))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                if let Some(path) = paths.paths().first() {
                    this.inspect(path.clone(), cx);
                }
            }))
            .child(self.sidebar(compact, window, cx))
            .child(
                div().flex_1().min_w_0().min_h_0().flex().child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .child(self.toolbar(cx))
                        .child(
                            div()
                                .id("content")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .px(px(if compact { 22. } else { 28. }))
                                .pt(px(12.))
                                .pb(px(30.))
                                .child(content),
                        )
                        .children(self.notice.as_ref().map(|notice| {
                            div()
                                .flex()
                                .items_center()
                                .gap(px(12.))
                                .px(px(24.))
                                .py(px(8.))
                                .border_t_1()
                                .border_color(rgb(p.line))
                                .bg(rgb(p.panel))
                                .child(
                                    div()
                                        .id("notice-text")
                                        .flex_1()
                                        .min_w_0()
                                        .max_h(px(68.))
                                        .overflow_y_scroll()
                                        .child(self.caption(notice.clone())),
                                )
                                .child(
                                    Button::new("dismiss-notice")
                                        .ghost()
                                        .small()
                                        .icon(Icon::default().path("icons/close.svg"))
                                        .tooltip("Dismiss message")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.notice = None;
                                            cx.notify();
                                        })),
                                )
                        })),
                ),
            )
            .when(self.apk.is_some(), |d| d.child(self.apk_sheet(cx)))
    }
}

#[cfg(test)]
mod catalog_visibility_tests {
    use super::is_library_app;

    #[::core::prelude::v1::test]
    fn library_excludes_system_apps_and_helpers_without_package_prefix_guessing() {
        let app = |package: &str, system| glidepod_runtime::guest::AndroidApp {
            package_id: package.into(),
            component: format!("{package}/.Main"),
            label: "App".into(),
            version: "1.0".into(),
            system,
            game: false,
            updated: 0,
            icon_png: String::new(),
            icon_path: None,
        };
        let catalog = [
            app("com.android.deskclock", true),
            app("dev.example.updated_system_app", true),
            app("dev.glidepod.widgets", false),
            app("dev.glidepod.input", false),
            app("dev.glidepod.notifications", false),
            app("studio.example.notes", false),
            app("com.android.user_installed", false),
            app("dev.glidepod.fixture", false),
        ];
        let visible = catalog
            .iter()
            .filter(|a| is_library_app(a))
            .map(|a| a.package_id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            visible,
            [
                "studio.example.notes",
                "com.android.user_installed",
                "dev.glidepod.fixture"
            ]
        );
    }
}
