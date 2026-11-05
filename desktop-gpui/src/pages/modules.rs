use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px};

use crate::app::AppState;
use crate::components::{button, card, label, pill, primary_button, section_title};
use crate::i18n::Text;
use crate::theme::metrics;

struct ModuleRow {
    name: &'static str,
    target: &'static str,
    matches: usize,
    strict: bool,
    enabled: bool,
}

impl AppState {
    pub(crate) fn page_modules(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme();
        let t = |text: Text| text.get(self.lang);
        let modules = [
            ModuleRow {
                name: "广告拦截",
                target: "REJECT",
                matches: 1284,
                strict: true,
                enabled: true,
            },
            ModuleRow {
                name: "流媒体解锁",
                target: "节点 · 日本",
                matches: 32,
                strict: false,
                enabled: true,
            },
            ModuleRow {
                name: "直连局域网",
                target: "DIRECT",
                matches: 6,
                strict: true,
                enabled: true,
            },
            ModuleRow {
                name: "AI 服务",
                target: "节点 · 美国",
                matches: 48,
                strict: false,
                enabled: false,
            },
        ];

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
                        t(Text::Modules),
                        17.,
                        theme.text(),
                        FontWeight::SEMIBOLD,
                    ))
                    .child(label(
                        format!("{} · 4 · revision 142", t(Text::Session)),
                        12.,
                        theme.secondary(),
                        FontWeight::NORMAL,
                    )),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(button(theme, t(Text::Refresh)))
                    .child(primary_button(theme, t(Text::Save))),
            );

        let cards = modules
            .into_iter()
            .map(|module| {
                card(theme)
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
                                    .child(label(
                                        module.name,
                                        13.5,
                                        theme.text(),
                                        FontWeight::SEMIBOLD,
                                    ))
                                    .when(module.strict, move |style| {
                                        style.child(pill(theme, "strict", theme.warning()))
                                    })
                                    .when(module.enabled, move |style| {
                                        style.child(pill(theme, t(Text::Running), theme.success()))
                                    })
                                    .when(!module.enabled, move |style| {
                                        style.child(pill(
                                            theme,
                                            t(Text::Stopped),
                                            theme.secondary(),
                                        ))
                                    }),
                            )
                            .child(label(
                                format!("{} · {} 条匹配", module.target, module.matches),
                                11.5,
                                theme.secondary(),
                                FontWeight::NORMAL,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(section_title(theme, "⋮⋮"))
                            .child(
                                div()
                                    .w(px(34.))
                                    .h(px(19.))
                                    .rounded(px(10.))
                                    .bg(if module.enabled {
                                        theme.accent()
                                    } else {
                                        theme.border()
                                    })
                                    .flex()
                                    .items_center()
                                    .px(px(2.))
                                    .justify_end()
                                    .when(!module.enabled, |style| style.justify_start())
                                    .child(div().size(px(15.)).rounded(px(8.)).bg(gpui::white())),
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
            .children(cards)
            .child(
                card(theme)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(label(
                        "工作区修订冲突与预览在 P5 接入",
                        12.,
                        theme.secondary(),
                        FontWeight::NORMAL,
                    ))
                    .child(
                        button(theme, "新增模块")
                            .id("add-module")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.notice = Some("模块编辑尚未移植".to_string().into());
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element()
    }
}
