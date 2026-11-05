use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px};

use crate::app::{AppState, Dialog};
use crate::components::{button, card, danger_button, label, pill, primary_button};
use crate::i18n::Text;
use crate::theme::metrics;

impl AppState {
    pub(crate) fn page_subscriptions(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme();
        let t = |text: Text| text.get(self.lang);

        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(label(
                        t(Text::Subscriptions),
                        17.,
                        theme.text(),
                        FontWeight::SEMIBOLD,
                    ))
                    .child(label(
                        format!("{} · 3", t(Text::Session)),
                        12.,
                        theme.secondary(),
                        FontWeight::NORMAL,
                    )),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(button(theme, t(Text::Import)))
                    .child(primary_button(theme, t(Text::Refresh))),
            );

        let rows = self
            .subscriptions
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let active = index == self.active_subscription;
                let latency_color = if item.latency_ms < 80 {
                    theme.success()
                } else if item.latency_ms < 160 {
                    theme.warning()
                } else {
                    theme.error()
                };
                let name = item.name.clone();
                let host = item.host.clone();
                let nodes = item.nodes;
                let updated = item.updated.clone();
                let latency = item.latency_ms;
                let index_for_use = index;
                let index_for_delete = index;

                card(theme)
                    .flex()
                    .items_center()
                    .gap_4()
                    .when(active, move |style| style.border_color(theme.accent()))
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
                                    .child(label(name, 13.5, theme.text(), FontWeight::SEMIBOLD))
                                    .when(active, move |style| {
                                        style.child(pill(theme, t(Text::Running), theme.accent()))
                                    }),
                            )
                            .child(label(host, 11.5, theme.secondary(), FontWeight::NORMAL))
                            .child(label(
                                format!("{} {} · {}", nodes, t(Text::Proxies), updated),
                                11.,
                                theme.secondary(),
                                FontWeight::NORMAL,
                            )),
                    )
                    .child(pill(
                        theme,
                        format!("{} {}ms", t(Text::Latency), latency),
                        latency_color,
                    ))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                button(theme, t(Text::Refresh))
                                    .id(("refresh-sub", index))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.notice = Some(
                                            "订阅刷新尚未连接后端（示例按钮）".to_string().into(),
                                        );
                                        this.active_subscription = index_for_use;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                danger_button(theme, t(Text::Delete))
                                    .id(("delete-sub", index))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.dialog =
                                            Some(Dialog::DeleteSubscription(index_for_delete));
                                        cx.notify();
                                    })),
                            ),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();

        div()
            .flex()
            .flex_col()
            .gap(px(metrics::GAP))
            .child(header)
            .children(rows)
            .when(self.subscriptions.is_empty(), |style| {
                style.child(
                    card(theme)
                        .flex()
                        .items_center()
                        .justify_center()
                        .h(px(120.))
                        .child(label(
                            t(Text::Empty),
                            13.,
                            theme.secondary(),
                            FontWeight::NORMAL,
                        )),
                )
            })
            .into_any_element()
    }
}
