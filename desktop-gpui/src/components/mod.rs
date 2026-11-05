pub mod text_input;

use gpui::{Div, Entity, FontWeight, Rgba, SharedString, div, prelude::*, px};

use crate::theme::AlphaColor;
use crate::theme::{ClientTheme, metrics};
use text_input::TextInput;

pub fn card(theme: ClientTheme) -> Div {
    div()
        .bg(theme.surface())
        .border_1()
        .border_color(theme.border())
        .rounded(px(metrics::CARD_RADIUS))
        .p(px(16.))
}

pub fn label(text: impl Into<SharedString>, size: f32, color: Rgba, weight: FontWeight) -> Div {
    div()
        .text_size(px(size))
        .text_color(color)
        .font_weight(weight)
        .line_height(px(size * 1.35))
        .child(text.into())
}

pub fn section_title(theme: ClientTheme, text: impl Into<SharedString>) -> Div {
    label(text, 13., theme.secondary(), FontWeight::SEMIBOLD)
}

#[allow(dead_code)]
pub fn divider(theme: ClientTheme) -> Div {
    div().h(px(1.)).w_full().bg(theme.border())
}

pub fn button(theme: ClientTheme, text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .h(px(32.))
        .px(px(12.))
        .rounded(px(8.))
        .bg(theme.surface())
        .border_1()
        .border_color(theme.border())
        .text_size(px(12.5))
        .text_color(theme.text())
        .cursor_pointer()
        .hover(move |style| style.bg(theme.selected()))
        .child(text.into())
}

pub fn primary_button(theme: ClientTheme, text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .h(px(32.))
        .px(px(14.))
        .rounded(px(8.))
        .bg(theme.accent())
        .text_size(px(12.5))
        .text_color(gpui::white())
        .cursor_pointer()
        .hover(move |style| style.opacity(0.9))
        .child(text.into())
}

pub fn danger_button(theme: ClientTheme, text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .h(px(32.))
        .px(px(12.))
        .rounded(px(8.))
        .bg(theme.surface())
        .border_1()
        .border_color(theme.error().alpha(0.4))
        .text_size(px(12.5))
        .text_color(theme.error())
        .cursor_pointer()
        .hover(move |style| style.bg(theme.error().alpha(0.08)))
        .child(text.into())
}

pub fn icon_button(theme: ClientTheme, glyph: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .size(px(30.))
        .rounded(px(6.))
        .text_size(px(14.))
        .text_color(theme.secondary())
        .cursor_pointer()
        .hover(move |style| style.bg(theme.selected()).text_color(theme.text()))
        .child(glyph)
}

pub fn search_box(theme: ClientTheme, input: &Entity<TextInput>) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .w_full()
        .overflow_hidden()
        .h(px(34.))
        .px(px(10.))
        .rounded(px(9.))
        .bg(theme.surface())
        .border_1()
        .border_color(theme.border())
        .text_color(theme.secondary())
        .child(div().text_size(px(13.)).child("⌕"))
        .child(input.clone())
}

pub fn pill(theme: ClientTheme, text: impl Into<SharedString>, color: Rgba) -> Div {
    let _ = theme;
    div()
        .flex()
        .items_center()
        .gap_1()
        .h(px(20.))
        .px(px(7.))
        .rounded(px(10.))
        .bg(color.alpha(0.12))
        .text_size(px(11.))
        .text_color(color)
        .child(text.into())
}

pub fn dot(color: Rgba) -> Div {
    div().size(px(6.)).rounded(px(3.)).bg(color)
}

pub fn nav_item(
    id: &'static str,
    glyph: &'static str,
    text: impl Into<SharedString>,
    active: bool,
    theme: ClientTheme,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_1()
        .flex_1()
        .mx(px(2.))
        .py(px(6.))
        .rounded(px(10.))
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
                .text_size(px(15.))
                .text_color(if active {
                    theme.accent()
                } else {
                    theme.secondary()
                })
                .child(glyph),
        )
        .child(
            div()
                .text_size(px(10.5))
                .text_color(if active {
                    theme.accent()
                } else {
                    theme.secondary()
                })
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .child(text.into()),
        )
}

pub fn metric_tile(
    theme: ClientTheme,
    title: impl Into<SharedString>,
    value: impl Into<SharedString>,
    unit: impl Into<SharedString>,
    color: Rgba,
    glyph: &'static str,
) -> Div {
    card(theme)
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(section_title(theme, title))
                .child(div().text_size(px(13.)).text_color(color).child(glyph)),
        )
        .child(
            div()
                .flex()
                .items_end()
                .gap_1()
                .child(label(value, 21., theme.text(), FontWeight::SEMIBOLD))
                .child(
                    div()
                        .pb(px(3.))
                        .text_size(px(11.))
                        .text_color(theme.secondary())
                        .child(unit.into()),
                ),
        )
}

pub fn kv_row(
    theme: ClientTheme,
    key: impl Into<SharedString>,
    value: impl Into<SharedString>,
) -> Div {
    let key: SharedString = key.into();
    let value: SharedString = value.into();
    div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(34.))
        .child(label(key, 12.5, theme.secondary(), FontWeight::NORMAL))
        .child(label(value, 12.5, theme.text(), FontWeight::MEDIUM))
}
