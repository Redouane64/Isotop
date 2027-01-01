// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A button with an icon and words.

use editor_api::Icon;
use editor_api::egui::{Button, Response, RichText, Role, TextStyle, Ui, WidgetInfo};

const ICON: f32 = 14.0;

/// `why` it is gray, if it is.
pub(crate) fn button(
    ui: &mut Ui,
    icon: Icon,
    text: &str,
    hint: &str,
    why: Option<&str>,
) -> Response {
    let letter = RichText::new(icon.letter()).font(Icon::font(ICON));
    let button = Button::new((letter, text));
    let button = ui.add_enabled(why.is_none(), button);
    let button = button
        .on_hover_text(hint)
        .on_disabled_hover_text(why.unwrap_or_default());
    // Without the letter of the icon.
    button.widget_info(|| WidgetInfo::labeled(Role::Button, why.is_none(), text));
    button
}

/// Of such a button, and a bit more.
pub(crate) fn width_of(ui: &Ui, text: &str) -> f32 {
    let font = TextStyle::Button.resolve(ui.style());
    let color = ui.visuals().text_color();
    let text = ui.fonts_mut(|fonts| fonts.layout_no_wrap(text.into(), font, color));
    let spacing = ui.spacing();
    ICON + spacing.icon_spacing + text.size().x + 2.0 * (spacing.button_padding.x + 1.0)
}
