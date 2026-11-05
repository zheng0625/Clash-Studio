use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*, px};

use crate::app::AppState;
use crate::components::{button, card, label, pill, primary_button, section_title};
use crate::i18n::Text;
use crate::theme::AlphaColor;
use crate::theme::metrics;

impl AppState {
    pub(crate) fn page_studio(&self, cx: &mut Context<Self>) -> AnyElement {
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
                        t(Text::Studio),
                        17.,
                        theme.text(),
                        FontWeight::SEMIBOLD,
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(label(
                                "机场 A · 日常 · rev 142",
                                11.5,
                                theme.secondary(),
                                FontWeight::NORMAL,
                            ))
                            .child(pill(theme, "draft", theme.warning())),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(button(theme, "预览"))
                    .child(button(theme, "历史"))
                    .child(primary_button(theme, "保存并发布")),
            );

        let files = [
            ("config.yaml", "当前发布"),
            ("rules.yaml", "1,284 条"),
            ("groups.yaml", "18 组"),
            ("modules.yaml", "4 模块"),
        ];

        let tree = card(theme)
            .w(px(228.))
            .flex()
            .flex_col()
            .gap_1()
            .child(section_title(theme, "工作区文件"))
            .children(files.into_iter().enumerate().map(|(index, (name, meta))| {
                let active = index == 0;
                div()
                    .id(SharedString::from(format!("studio-file-{index}")))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .when(active, move |style| style.bg(theme.accent_soft()))
                    .hover(move |style| {
                        if active {
                            style
                        } else {
                            style.bg(theme.selected())
                        }
                    })
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(if active { theme.accent() } else { theme.text() })
                            .child(name),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(theme.secondary())
                            .child(meta),
                    )
            }));

        let source = "mixed-port: 7890\nallow-lan: true\nmode: rule\nlog-level: info\n\nproxies:\n  - name: \"香港 01\"\n    type: ss\n    server: hk1.example.com\n    port: 443\n\nproxy-groups:\n  - name: 自动选择\n    type: url-test\n    url: http://www.gstatic.com/generate_204\n\nrules:\n  - DOMAIN-SUFFIX,github.com,节点 001\n  - GEOIP,CN,DIRECT\n  - MATCH,自动选择\n";

        let editor = card(theme).flex_1().p(px(0.)).flex().flex_col().child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .h(px(34.))
                .px(px(12.))
                .border_b_1()
                .border_color(theme.border())
                .child(label(
                    "config.yaml",
                    11.5,
                    theme.secondary(),
                    FontWeight::MEDIUM,
                ))
                .child(label(
                    "UTF-8 · LF",
                    10.5,
                    theme.secondary(),
                    FontWeight::NORMAL,
                )),
        );

        let editor = editor.child(
            div()
                .id("studio-source")
                .flex()
                .flex_col()
                .h(px(520.))
                .overflow_y_scroll()
                .p(px(10.))
                .font_family("Consolas")
                .text_size(px(12.))
                .children(source.lines().enumerate().map(|(index, line)| {
                    div()
                        .flex()
                        .gap_3()
                        .h(px(18.))
                        .child(
                            div()
                                .w(px(30.))
                                .text_color(theme.secondary().alpha(0.7))
                                .child(format!("{}", index + 1)),
                        )
                        .child(div().text_color(theme.text()).child(line.to_string()))
                })),
        );

        div()
            .flex()
            .flex_col()
            .gap(px(metrics::GAP))
            .child(header)
            .child(div().flex().gap_3().items_start().child(tree).child(editor))
            .child(
                card(theme)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(label(
                        "草稿修订、冲突保护与 AI 路由在 P5 接入；当前编辑器为只读样例。",
                        11.5,
                        theme.secondary(),
                        FontWeight::NORMAL,
                    ))
                    .child(
                        button(theme, "打开旧版编辑器")
                            .id("open-legacy-editor")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.notice = Some("旧版编辑器跳转尚未接入".to_string().into());
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element()
    }
}
