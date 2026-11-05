use gpui::{
    App, Application, Bounds, Context, FocusHandle, FontWeight, KeyBinding, MouseButton,
    SharedString, Window, WindowBounds, WindowOptions, actions, div, prelude::*, px, rgb, size,
};

use crate::components::text_input::{self, TextInput};
use crate::components::{button, icon_button, label, nav_item, primary_button};
use crate::i18n::{Language, Text};
use crate::pages::Page;
use crate::theme::AlphaColor;
use crate::theme::{ClientTheme, ThemeMode, metrics};

actions!(clash_studio, [Dismiss]);

#[derive(Clone)]
pub struct Subscription {
    pub name: String,
    pub host: String,
    pub nodes: usize,
    pub updated: String,
    pub latency_ms: u32,
}

#[derive(Clone)]
pub struct ProxyNode {
    pub name: String,
    pub group: String,
    pub kind: String,
    pub delay: Option<u32>,
    pub selected: bool,
}

#[derive(Clone)]
pub struct ConnectionRow {
    pub host: String,
    pub process: String,
    pub rule: String,
    pub chain: String,
    pub upload: u64,
    pub download: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Dialog {
    DeleteSubscription(usize),
}

pub struct AppState {
    pub(crate) page: Page,
    pub(crate) lang: Language,
    pub(crate) mode: ThemeMode,
    pub(crate) search: gpui::Entity<TextInput>,
    pub(crate) subscriptions: Vec<Subscription>,
    pub(crate) proxies: Vec<ProxyNode>,
    pub(crate) connections: Vec<ConnectionRow>,
    pub(crate) running: bool,
    pub(crate) active_subscription: usize,
    pub(crate) active_proxy: usize,
    pub(crate) dialog: Option<Dialog>,
    pub(crate) notice: Option<SharedString>,
    pub(crate) focus: FocusHandle,
}

impl AppState {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextInput::new("", cx));
        cx.observe(&search, |_, _, cx| cx.notify()).detach();

        let focus = cx.focus_handle();
        focus.focus(window);

        let state = Self {
            page: Page::Overview,
            lang: Language::Zh,
            mode: ThemeMode::Light,
            search,
            subscriptions: demo_subscriptions(),
            proxies: demo_proxies(),
            connections: demo_connections(),
            running: true,
            active_subscription: 0,
            active_proxy: 0,
            dialog: None,
            notice: None,
            focus,
        };
        state.sync_theme(cx);
        state.sync_search_placeholder(cx);
        state
    }

    pub(crate) fn theme(&self) -> ClientTheme {
        self.mode.theme()
    }

    pub(crate) fn t(&self, text: Text) -> &'static str {
        text.get(self.lang)
    }

    pub(crate) fn sync_theme(&self, cx: &mut Context<Self>) {
        let theme = self.theme();
        self.search.update(cx, |input, _| {
            input.set_colors(theme.text(), theme.accent(), theme.accent().alpha(0.22));
        });
    }

    fn sync_search_placeholder(&self, cx: &mut Context<Self>) {
        let placeholder = match self.page {
            Page::Proxies => self.t(Text::SearchProxies),
            Page::Connections => self.t(Text::SearchConnections),
            Page::Settings => self.t(Text::SearchLogs),
            _ => self.t(Text::Search),
        };
        self.search
            .update(cx, |input, _| input.set_placeholder(placeholder));
    }

    pub(crate) fn navigate(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page != page {
            self.page = page;
            self.search.update(cx, |input, cx| input.clear(cx));
            self.sync_search_placeholder(cx);
            cx.notify();
        }
    }

    fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        self.mode = match self.mode {
            ThemeMode::Light => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::Light,
        };
        self.sync_theme(cx);
        cx.notify();
    }

    pub(crate) fn toggle_language(&mut self, cx: &mut Context<Self>) {
        self.lang = self.lang.next();
        self.sync_search_placeholder(cx);
        cx.notify();
    }

    pub(crate) fn toggle_running(&mut self, cx: &mut Context<Self>) {
        self.running = !self.running;
        self.notice = Some(
            if self.running {
                self.t(Text::DemoNotice)
            } else {
                self.t(Text::DemoNotice)
            }
            .to_string()
            .into(),
        );
        cx.notify();
    }

    fn dismiss(&mut self, _: &Dismiss, _: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.take().is_some() {
            cx.notify();
        }
    }

    fn close_dialog(&mut self, cx: &mut Context<Self>) {
        self.dialog = None;
        cx.notify();
    }

    fn confirm_dialog(&mut self, cx: &mut Context<Self>) {
        if let Some(Dialog::DeleteSubscription(index)) = self.dialog {
            if index < self.subscriptions.len() {
                self.subscriptions.remove(index);
                if self.active_subscription >= self.subscriptions.len() {
                    self.active_subscription = self.subscriptions.len().saturating_sub(1);
                }
            }
        }
        self.dialog = None;
        cx.notify();
    }

    fn titlebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme();
        div()
            .flex()
            .items_center()
            .h(px(metrics::TITLEBAR_HEIGHT))
            .w_full()
            .px(px(14.))
            .gap_3()
            .bg(theme.sidebar())
            .border_b_1()
            .border_color(theme.border())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(24.))
                    .rounded(px(7.))
                    .bg(theme.accent())
                    .text_size(px(11.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(gpui::white())
                    .child("CS"),
            )
            .child(label(
                self.t(Text::AppName),
                13.,
                theme.sidebar_text(),
                FontWeight::SEMIBOLD,
            ))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(theme.secondary())
                    .child("›"),
            )
            .child(label(
                self.page.title(self.lang),
                12.5,
                theme.secondary(),
                FontWeight::MEDIUM,
            ))
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        icon_button(theme, "☀")
                            .id("theme-toggle")
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_theme(cx))),
                    )
                    .child(
                        icon_button(theme, "文")
                            .id("language-toggle")
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_language(cx))),
                    )
                    .child(
                        icon_button(theme, "—")
                            .id("window-min")
                            .on_click(|_, window, _| window.minimize_window()),
                    )
                    .child(
                        icon_button(theme, "▢")
                            .id("window-max")
                            .on_click(|_, window, _| window.zoom_window()),
                    )
                    .child(
                        icon_button(theme, "✕")
                            .id("window-close")
                            .on_click(|_, window, _| window.remove_window()),
                    ),
            )
    }

    fn bottom_nav(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme();
        div()
            .flex()
            .items_center()
            .h(px(metrics::BOTTOM_NAV_HEIGHT))
            .w_full()
            .px(px(10.))
            .bg(theme.sidebar())
            .border_t_1()
            .border_color(theme.border())
            .children(
                Page::all()
                    .into_iter()
                    .map(|page| {
                        nav_item(
                            page.id(),
                            page.glyph(),
                            page.title(self.lang),
                            self.page == page,
                            theme,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| this.navigate(page, cx)))
                    })
                    .collect::<Vec<_>>(),
            )
    }

    fn dialog_overlay(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme();
        let (title, body, confirm) = match self.dialog {
            Some(Dialog::DeleteSubscription(_)) => (
                self.t(Text::DeleteSubscriptionTitle),
                self.t(Text::DeleteSubscriptionBody),
                self.t(Text::ConfirmDelete),
            ),
            None => ("", "", ""),
        };
        let kind = self.dialog;

        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0x000000).alpha(0.38))
            .child(
                div()
                    .id("dialog-card")
                    .w(px(420.))
                    .rounded(px(14.))
                    .bg(theme.surface())
                    .border_1()
                    .border_color(theme.border())
                    .p(px(20.))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(label(title, 15., theme.text(), FontWeight::SEMIBOLD))
                    .child(label(body, 12.5, theme.secondary(), FontWeight::NORMAL))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .mt(px(6.))
                            .child(
                                button(theme, self.t(Text::Cancel))
                                    .id("dialog-cancel")
                                    .on_click(cx.listener(|this, _, _, cx| this.close_dialog(cx))),
                            )
                            .child(
                                primary_button(theme, confirm)
                                    .id("dialog-confirm")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let _ = kind;
                                        this.confirm_dialog(cx)
                                    })),
                            ),
                    ),
            )
    }
}

impl Render for AppState {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme();
        let content = match self.page {
            Page::Overview => self.page_overview(cx),
            Page::Subscriptions => self.page_subscriptions(cx),
            Page::Modules => self.page_modules(cx),
            Page::Proxies => self.page_proxies(cx),
            Page::Connections => self.page_connections(cx),
            Page::Studio => self.page_studio(cx),
            Page::Settings => self.page_settings(cx),
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme.background())
            .text_color(theme.text())
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::dismiss))
            .child(self.titlebar(cx))
            .child(
                div()
                    .id("page-scroll")
                    .flex_1()
                    .w_full()
                    .overflow_y_scroll()
                    .p(px(16.))
                    .child(content),
            )
            .child(self.bottom_nav(cx))
            .when(self.dialog.is_some(), |this| {
                this.child(self.dialog_overlay(cx))
            })
    }
}

pub fn run() {
    Application::new().run(|cx: &mut App| {
        cx.bind_keys([
            KeyBinding::new("backspace", text_input::Backspace, None),
            KeyBinding::new("delete", text_input::Delete, None),
            KeyBinding::new("left", text_input::Left, None),
            KeyBinding::new("right", text_input::Right, None),
            KeyBinding::new("shift-left", text_input::SelectLeft, None),
            KeyBinding::new("shift-right", text_input::SelectRight, None),
            KeyBinding::new("ctrl-a", text_input::SelectAll, None),
            KeyBinding::new("ctrl-v", text_input::Paste, None),
            KeyBinding::new("ctrl-c", text_input::Copy, None),
            KeyBinding::new("ctrl-x", text_input::Cut, None),
            KeyBinding::new("home", text_input::Home, None),
            KeyBinding::new("end", text_input::End, None),
            KeyBinding::new("escape", Dismiss, None),
        ]);

        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(
            None,
            size(px(metrics::WINDOW_WIDTH), px(metrics::WINDOW_HEIGHT)),
            cx,
        );
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(metrics::MIN_WIDTH), px(metrics::MIN_HEIGHT))),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some("Clash Studio".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                ..Default::default()
            },
            |window, cx| cx.new(|cx| AppState::new(window, cx)),
        )
        .unwrap();
        cx.activate(true);
    });
}

fn demo_subscriptions() -> Vec<Subscription> {
    vec![
        Subscription {
            name: "机场 A · 日常".into(),
            host: "sub.example.com".into(),
            nodes: 86,
            updated: "2026-11-05 09:12".into(),
            latency_ms: 42,
        },
        Subscription {
            name: "自建 · 香港".into(),
            host: "hk.internal.lan".into(),
            nodes: 12,
            updated: "2026-11-04 21:40".into(),
            latency_ms: 28,
        },
        Subscription {
            name: "Test · long unicode name 测试订阅".into(),
            host: "mirror.example.org".into(),
            nodes: 204,
            updated: "2026-10-30 18:05".into(),
            latency_ms: 118,
        },
    ]
}

fn demo_proxies() -> Vec<ProxyNode> {
    let groups = ["自动选择", "香港", "日本", "新加坡", "美国"];
    let kinds = ["Shadowsocks", "VLESS", "Hysteria2", "Trojan"];
    let mut nodes = Vec::with_capacity(200);
    for index in 0..200 {
        nodes.push(ProxyNode {
            name: format!("{} {:03} · 节点", groups[index % groups.len()], index + 1),
            group: groups[index % groups.len()].to_string(),
            kind: kinds[index % kinds.len()].to_string(),
            delay: if index % 11 == 0 {
                None
            } else {
                Some(28 + (index as u32 * 37) % 320)
            },
            selected: index == 0,
        });
    }
    nodes
}

fn demo_connections() -> Vec<ConnectionRow> {
    let hosts = [
        "github.com",
        "api.github.com",
        "cdn.jsdelivr.net",
        "registry.npmjs.org",
        "www.youtube.com",
        "docs.rs",
        "crates.io",
        "steamcommunity.com",
    ];
    let processes = ["chrome.exe", "Code.exe", "msedge.exe", "clash-studio.exe"];
    let rules = ["DOMAIN-SUFFIX", "DOMAIN-KEYWORD", "GEOIP", "MATCH"];
    let chains = [
        "节点 001 · 香港",
        "节点 028 · 日本",
        "DIRECT",
        "节点 077 · 美国",
    ];
    (0..40)
        .map(|index| ConnectionRow {
            host: format!(
                "{}{}",
                hosts[index % hosts.len()],
                if index > 7 { "" } else { "" }
            ),
            process: processes[index % processes.len()].to_string(),
            rule: format!(
                "{},{}",
                rules[index % rules.len()],
                hosts[index % hosts.len()]
            ),
            chain: chains[index % chains.len()].to_string(),
            upload: 1_024 * (index as u64 + 3),
            download: 8_192 * (index as u64 + 11),
        })
        .collect()
}
