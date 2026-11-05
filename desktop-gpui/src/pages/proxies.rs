use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*, px};

use crate::app::AppState;
use crate::components::{button, card, label, pill, search_box};
use crate::i18n::Text;
use crate::theme::metrics;

impl AppState {
    pub(crate) fn page_proxies(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme();
        let t = |text: Text| text.get(self.lang);
        let query = self.search.read(cx).text().to_lowercase();
        let filtered: Vec<(usize, &crate::app::ProxyNode)> = self
            .proxies
            .iter()
            .enumerate()
            .filter(|(_, node)| {
                query.is_empty()
                    || node.name.to_lowercase().contains(&query)
                    || node.group.to_lowercase().contains(&query)
                    || node.kind.to_lowercase().contains(&query)
            })
            .collect();
        let total = filtered.len();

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
                        t(Text::Proxies),
                        17.,
                        theme.text(),
                        FontWeight::SEMIBOLD,
                    ))
                    .child(label(
                        format!("{} · {}", t(Text::Latency), total),
                        12.,
                        theme.secondary(),
                        FontWeight::NORMAL,
                    )),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().w(px(260.)).child(search_box(theme, &self.search)))
                    .child(button(theme, t(Text::Refresh))),
            );

        let groups = ["自动选择", "香港", "日本", "新加坡", "美国"];
        let group_bar = div()
            .flex()
            .items_center()
            .gap_2()
            .children(groups.into_iter().map(|group| {
                let active = query == group.to_lowercase();
                div()
                    .id(SharedString::from(format!("group-{group}")))
                    .h(px(26.))
                    .px(px(10.))
                    .rounded(px(13.))
                    .flex()
                    .items_center()
                    .text_size(px(11.5))
                    .cursor_pointer()
                    .bg(if active {
                        theme.accent()
                    } else {
                        theme.surface()
                    })
                    .text_color(if active {
                        gpui::rgb(0xFFFFFF)
                    } else {
                        theme.secondary()
                    })
                    .border_1()
                    .border_color(if active {
                        theme.accent()
                    } else {
                        theme.border()
                    })
                    .child(group)
            }));

        let rows = filtered
            .iter()
            .take(200)
            .map(|(index, node)| {
                let selected = *index == self.active_proxy;
                let index_for_click = *index;
                let delay_color = match node.delay {
                    Some(value) if value < 90 => theme.success(),
                    Some(value) if value < 180 => theme.warning(),
                    Some(_) => theme.error(),
                    None => theme.secondary(),
                };
                let delay_text = node
                    .delay
                    .map(|value| format!("{value} ms"))
                    .unwrap_or_else(|| "—".to_string());

                div()
                    .id(SharedString::from(format!("proxy-row-{index}")))
                    .flex()
                    .items_center()
                    .gap_3()
                    .h(px(38.))
                    .px(px(10.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .bg(if selected {
                        theme.accent_soft()
                    } else {
                        theme.surface()
                    })
                    .hover(move |style| {
                        if selected {
                            style
                        } else {
                            style.bg(theme.selected())
                        }
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.active_proxy = index_for_click;
                        cx.notify();
                    }))
                    .child(div().size(px(7.)).rounded(px(4.)).bg(if selected {
                        theme.accent()
                    } else {
                        theme.border()
                    }))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(12.5))
                            .text_color(theme.text())
                            .child(node.name.clone()),
                    )
                    .child(
                        div()
                            .w(px(96.))
                            .text_size(px(11.))
                            .text_color(theme.secondary())
                            .child(node.kind.clone()),
                    )
                    .child(pill(theme, node.group.clone(), theme.accent()))
                    .child(
                        div()
                            .w(px(64.))
                            .text_size(px(11.5))
                            .text_color(delay_color)
                            .child(delay_text),
                    )
            })
            .collect::<Vec<_>>();

        div()
            .flex()
            .flex_col()
            .gap(px(metrics::GAP))
            .child(header)
            .child(group_bar)
            .child(
                card(theme).flex().flex_col().gap(px(2.)).p(px(6.)).child(
                    div()
                        .id("proxy-list")
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .h(px(520.))
                        .overflow_y_scroll()
                        .children(rows),
                ),
            )
            .when(self.proxies.is_empty(), |style| {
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
