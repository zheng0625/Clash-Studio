use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px};

use crate::app::AppState;
use crate::components::{
    card, dot, kv_row, label, metric_tile, pill, primary_button, section_title,
};
use crate::i18n::Text;
use crate::theme::AlphaColor;
use crate::theme::metrics;

impl AppState {
    pub(crate) fn page_overview(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme();
        let t = |text: Text| text.get(self.lang);
        let status_color = if self.running {
            theme.success()
        } else {
            theme.secondary()
        };
        let active = self
            .subscriptions
            .get(self.active_subscription)
            .map(|item| item.name.clone())
            .unwrap_or_else(|| t(Text::Empty).to_string());

        let hero = card(theme)
            .flex()
            .items_center()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .flex_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(dot(status_color))
                            .child(label(
                                if self.running {
                                    t(Text::Running)
                                } else {
                                    t(Text::Stopped)
                                },
                                14.,
                                theme.text(),
                                FontWeight::SEMIBOLD,
                            ))
                            .child(pill(theme, t(Text::DemoNotice), theme.warning())),
                    )
                    .child(label(
                        format!("{} · {}", t(Text::ActiveConfig), active),
                        12.5,
                        theme.secondary(),
                        FontWeight::NORMAL,
                    )),
            )
            .child(
                primary_button(
                    theme,
                    if self.running {
                        t(Text::Stop)
                    } else {
                        t(Text::Start)
                    },
                )
                .id("toggle-runtime")
                .on_click(cx.listener(|this, _, _, cx| this.toggle_running(cx))),
            );

        let metrics_row = div()
            .flex()
            .gap_3()
            .child(metric_tile(
                theme,
                t(Text::Upload),
                "12.4",
                "KB/s",
                theme.accent(),
                "↑",
            ))
            .child(metric_tile(
                theme,
                t(Text::Download),
                "386",
                "KB/s",
                theme.success(),
                "↓",
            ))
            .child(metric_tile(
                theme,
                t(Text::Memory),
                "68.2",
                "MB",
                theme.warning(),
                "▤",
            ));

        let traffic = card(theme)
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(section_title(theme, t(Text::Traffic)))
                    .child(label(
                        format!("{} · 60s", t(Text::Session)),
                        11.5,
                        theme.secondary(),
                        FontWeight::NORMAL,
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(2.))
                    .h(px(96.))
                    .w_full()
                    .children((0..72).map(|index| {
                        let wave = ((index as f32 * 0.37).sin() * 0.35 + 0.55).abs();
                        let bump = if index % 17 < 4 { 0.25 } else { 0.0 };
                        let height = (16.0 + (wave + bump) * 72.0).min(92.0);
                        div().flex_1().h(px(height)).rounded(px(2.)).bg(theme
                            .accent()
                            .alpha(if index % 9 == 0 { 0.85 } else { 0.35 }))
                    })),
            );

        let config_card = card(theme)
            .flex()
            .flex_col()
            .gap_1()
            .child(section_title(theme, t(Text::ActiveConfig)))
            .child(kv_row(theme, "Profile", "机场 A · 日常"))
            .child(kv_row(theme, "Revision", "rev 142"))
            .child(kv_row(theme, "Mixed port", "7890"))
            .child(kv_row(theme, "Mode", "rule"));

        let modules_card = card(theme)
            .flex()
            .flex_col()
            .gap_1()
            .child(section_title(theme, t(Text::Modules)))
            .child(kv_row(theme, "广告拦截", "启用 · 1,284 条"))
            .child(kv_row(theme, "流媒体解锁", "启用 · 32 条"))
            .child(kv_row(theme, "直连局域网", "启用 · 6 条"))
            .child(kv_row(theme, "严格模式", "关闭"));

        div()
            .flex()
            .flex_col()
            .gap(px(metrics::GAP))
            .child(hero)
            .child(metrics_row)
            .child(traffic)
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(div().flex_1().child(config_card))
                    .child(div().flex_1().child(modules_card)),
            )
            .into_any_element()
    }
}
