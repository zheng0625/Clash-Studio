use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px};

use crate::app::AppState;
use crate::components::{button, card, label, search_box};
use crate::i18n::Text;
use crate::theme::AlphaColor;
use crate::theme::metrics;

impl AppState {
    pub(crate) fn page_connections(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme();
        let t = |text: Text| text.get(self.lang);
        let query = self.search.read(cx).text().to_lowercase();
        let rows: Vec<_> = self
            .connections
            .iter()
            .filter(|row| {
                query.is_empty()
                    || row.host.to_lowercase().contains(&query)
                    || row.process.to_lowercase().contains(&query)
                    || row.rule.to_lowercase().contains(&query)
            })
            .take(60)
            .collect();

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
                        t(Text::Connections),
                        17.,
                        theme.text(),
                        FontWeight::SEMIBOLD,
                    ))
                    .child(label(
                        format!("{} · 40", t(Text::Session)),
                        12.,
                        theme.secondary(),
                        FontWeight::NORMAL,
                    )),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().w(px(280.)).child(search_box(theme, &self.search)))
                    .child(button(theme, t(Text::Refresh))),
            );

        let head = div()
            .flex()
            .items_center()
            .gap_3()
            .h(px(30.))
            .px(px(10.))
            .text_size(px(11.))
            .text_color(theme.secondary())
            .border_b_1()
            .border_color(theme.border())
            .child(div().flex_1().child("Host"))
            .child(div().w(px(120.)).child("Process"))
            .child(div().w(px(180.)).child("Rule"))
            .child(div().w(px(120.)).child("Chain"))
            .child(div().w(px(70.)).child("Up"))
            .child(div().w(px(70.)).child("Down"));

        let body = rows
            .into_iter()
            .map(|row| {
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .h(px(34.))
                    .px(px(10.))
                    .border_b_1()
                    .border_color(theme.border().alpha(0.5))
                    .text_size(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .text_color(theme.text())
                            .child(row.host.clone()),
                    )
                    .child(
                        div()
                            .w(px(120.))
                            .text_color(theme.secondary())
                            .child(row.process.clone()),
                    )
                    .child(
                        div()
                            .w(px(180.))
                            .text_color(theme.secondary())
                            .child(row.rule.clone()),
                    )
                    .child(
                        div()
                            .w(px(120.))
                            .text_color(theme.accent())
                            .child(row.chain.clone()),
                    )
                    .child(
                        div()
                            .w(px(70.))
                            .text_color(theme.secondary())
                            .child(format!("{} KB", row.upload / 1024)),
                    )
                    .child(
                        div()
                            .w(px(70.))
                            .text_color(theme.secondary())
                            .child(format!("{} KB", row.download / 1024)),
                    )
            })
            .collect::<Vec<_>>();

        div()
            .flex()
            .flex_col()
            .gap(px(metrics::GAP))
            .child(header)
            .child(
                card(theme).p(px(0.)).flex().flex_col().child(head).child(
                    div()
                        .id("connection-list")
                        .flex()
                        .flex_col()
                        .h(px(560.))
                        .overflow_y_scroll()
                        .children(body),
                ),
            )
            .into_any_element()
    }
}
