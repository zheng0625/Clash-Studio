use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px};

use crate::app::{AppState, Dialog};
use crate::components::{button, card, danger_button, kv_row, label, pill, section_title};
use crate::i18n::Text;
use crate::theme::{ThemeMode, metrics};

impl AppState {
    pub(crate) fn page_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme();
        let t = |text: Text| text.get(self.lang);

        let header = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(label(
                t(Text::Settings),
                17.,
                theme.text(),
                FontWeight::SEMIBOLD,
            ))
            .child(label(
                "1.3.0 · Windows x64 · GPUI preview",
                12.,
                theme.secondary(),
                FontWeight::NORMAL,
            ));

        let appearance = card(theme)
            .flex()
            .flex_col()
            .gap_1()
            .child(section_title(theme, t(Text::Appearance)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(38.))
                    .child(label(
                        t(Text::Theme),
                        12.5,
                        theme.secondary(),
                        FontWeight::NORMAL,
                    ))
                    .child(
                        div()
                            .flex()
                            .gap_1()
                            .child(
                                button(theme, t(Text::Light))
                                    .id("theme-light")
                                    .when(self.mode == ThemeMode::Light, move |style| {
                                        style
                                            .border_color(theme.accent())
                                            .text_color(theme.accent())
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.mode = ThemeMode::Light;
                                        this.sync_theme(cx);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                button(theme, t(Text::Dark))
                                    .id("theme-dark")
                                    .when(self.mode == ThemeMode::Dark, move |style| {
                                        style
                                            .border_color(theme.accent())
                                            .text_color(theme.accent())
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.mode = ThemeMode::Dark;
                                        this.sync_theme(cx);
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(38.))
                    .child(label(
                        t(Text::LanguageLabel),
                        12.5,
                        theme.secondary(),
                        FontWeight::NORMAL,
                    ))
                    .child(
                        button(
                            theme,
                            match self.lang {
                                crate::i18n::Language::Zh => "中文 → English",
                                crate::i18n::Language::En => "English → 中文",
                            },
                        )
                        .id("settings-language")
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_language(cx))),
                    ),
            )
            .child(kv_row(theme, "柔和背景", "开启（迁移至 P3）"))
            .child(kv_row(theme, "图片背景", "未迁移"));

        let network = card(theme)
            .flex()
            .flex_col()
            .gap_1()
            .child(section_title(theme, t(Text::Network)))
            .child(kv_row(theme, "Mixed port", "7890"))
            .child(kv_row(theme, "系统代理", "已接管 · WinINET"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(34.))
                    .child(label("TUN", 12.5, theme.secondary(), FontWeight::NORMAL))
                    .child(pill(theme, "需要管理员", theme.warning())),
            )
            .child(kv_row(theme, "允许局域网", "关闭"))
            .child(kv_row(theme, "DNS 覆写", "关闭"));

        let diagnostics = card(theme)
            .flex()
            .flex_col()
            .gap_1()
            .child(section_title(theme, t(Text::Diagnostics)))
            .child(kv_row(theme, "内核", "Mihomo 1.19.x · 运行中"))
            .child(kv_row(theme, "GeoData", "2026-10-28 · 已更新"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(38.))
                    .child(label(
                        "运行日志",
                        12.5,
                        theme.secondary(),
                        FontWeight::NORMAL,
                    ))
                    .child(
                        button(theme, "查看日志")
                            .id("open-logs")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.notice = Some("日志页在 P4 接入".to_string().into());
                                cx.notify();
                            })),
                    ),
            );

        let danger = card(theme)
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(label(
                        "删除示例订阅",
                        12.5,
                        theme.text(),
                        FontWeight::SEMIBOLD,
                    ))
                    .child(label(
                        "用于验证嵌套确认框与 Escape 处理",
                        11.,
                        theme.secondary(),
                        FontWeight::NORMAL,
                    )),
            )
            .child(
                danger_button(theme, t(Text::Delete))
                    .id("settings-delete")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.dialog = Some(Dialog::DeleteSubscription(0));
                        cx.notify();
                    })),
            );

        div()
            .flex()
            .flex_col()
            .gap(px(metrics::GAP))
            .child(header)
            .child(
                div()
                    .flex()
                    .gap_3()
                    .items_start()
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(metrics::GAP))
                            .child(appearance)
                            .child(danger),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(metrics::GAP))
                            .child(network)
                            .child(diagnostics),
                    ),
            )
            .into_any_element()
    }
}
