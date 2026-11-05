mod connections;
mod modules;
mod overview;
mod proxies;
mod settings;
mod studio;
mod subscriptions;

use crate::i18n::{Language, Text};
use crate::theme::ClientTheme;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Overview,
    Subscriptions,
    Modules,
    Proxies,
    Connections,
    Studio,
    Settings,
}

impl Page {
    pub fn all() -> [Page; 7] {
        [
            Page::Overview,
            Page::Subscriptions,
            Page::Modules,
            Page::Proxies,
            Page::Connections,
            Page::Studio,
            Page::Settings,
        ]
    }

    pub fn id(self) -> &'static str {
        match self {
            Page::Overview => "nav-overview",
            Page::Subscriptions => "nav-subscriptions",
            Page::Modules => "nav-modules",
            Page::Proxies => "nav-proxies",
            Page::Connections => "nav-connections",
            Page::Studio => "nav-studio",
            Page::Settings => "nav-settings",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            Page::Overview => "◉",
            Page::Subscriptions => "⤓",
            Page::Modules => "⧉",
            Page::Proxies => "⇄",
            Page::Connections => "⇆",
            Page::Studio => "⟨⟩",
            Page::Settings => "⚙",
        }
    }

    pub fn title(self, language: Language) -> &'static str {
        match self {
            Page::Overview => Text::Overview.get(language),
            Page::Subscriptions => Text::Subscriptions.get(language),
            Page::Modules => Text::Modules.get(language),
            Page::Proxies => Text::Proxies.get(language),
            Page::Connections => Text::Connections.get(language),
            Page::Studio => Text::Studio.get(language),
            Page::Settings => Text::Settings.get(language),
        }
    }
}

/// Shared heading block used by pages that are still being ported.
#[allow(dead_code)]
pub(crate) fn placeholder(
    theme: ClientTheme,
    language: Language,
    title: &'static str,
    note: &'static str,
) -> gpui::Div {
    use crate::components::{card, label};
    use gpui::prelude::*;
    use gpui::{FontWeight, div, px};

    card(theme)
        .flex()
        .flex_col()
        .gap_2()
        .child(label(title, 15., theme.text(), FontWeight::SEMIBOLD))
        .child(label(note, 12.5, theme.secondary(), FontWeight::NORMAL))
        .child(
            div()
                .mt(px(4.))
                .text_size(px(11.5))
                .text_color(theme.warning())
                .child(Text::PagePlaceholder.get(language)),
        )
}
