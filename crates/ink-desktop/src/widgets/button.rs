use rune::{Color, El, Icon, IntoPressHandler, TextStyle};
use rune_kit::{ButtonSkin, ButtonVariant, ControlSize, Kit};

use crate::wet;

/// The kit's button, filled with ink under the pointer in the look that has it. Pools are told apart
/// by the line that makes the button and by its label.
pub struct Button {
    inner: rune_kit::Button,
    variant: ButtonVariant,
    pool: Option<String>,
    disabled: bool,
}

impl Button {
    #[track_caller]
    pub fn new(label: impl Into<String>) -> Self {
        let label = label.into();
        let at = std::panic::Location::caller();
        Self {
            pool: crate::theme::ink()
                .wet
                .map(|_| format!("{}:{}/{label}", at.file(), at.line())),
            inner: rune_kit::Button::new(label),
            variant: ButtonVariant::Neutral,
            disabled: false,
        }
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self.inner = self.inner.variant(variant);
        self
    }

    pub fn control_size(mut self, size: ControlSize) -> Self {
        self.inner = self.inner.control_size(size);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled |= disabled;
        self.inner = self.inner.disabled(disabled);
        self
    }

    pub fn pressed(mut self, on: bool) -> Self {
        self.inner = self.inner.pressed(on);
        self
    }

    pub fn press_on_return(mut self, on: bool) -> Self {
        self.inner = self.inner.press_on_return(on);
        self
    }

    pub fn trailing(mut self, el: El) -> Self {
        self.inner = self.inner.trailing(el);
        self
    }

    pub fn icon(mut self, glyph: &'static Icon) -> Self {
        self.inner = self.inner.icon(glyph);
        self
    }

    pub fn leading_with(mut self, make: impl FnMut(Color) -> El + 'static) -> Self {
        self.inner = self.inner.leading_with(make);
        self
    }

    pub fn trailing_with(mut self, make: impl FnMut(Color) -> El + 'static) -> Self {
        self.inner = self.inner.trailing_with(make);
        self
    }

    pub fn label_with(mut self, make: impl FnOnce(TextStyle, Color) -> El + 'static) -> Self {
        self.inner = self.inner.label_with(make);
        self
    }

    pub fn skin_with(mut self, change: impl FnOnce(ButtonSkin) -> ButtonSkin + 'static) -> Self {
        self.inner = self.inner.skin_with(change);
        self
    }

    pub fn help(mut self, help: impl Into<String>) -> Self {
        self.inner = self.inner.help(help);
        self
    }

    pub fn on_press<M>(mut self, press: impl IntoPressHandler<M>) -> Self {
        self.inner = self.inner.on_press(press);
        self
    }

    pub fn build(self, k: &Kit) -> El {
        let button = self.inner.build(k);
        let Some(pool) = self.pool else {
            return button;
        };
        if self.disabled || !matches!(self.variant, ButtonVariant::Contrast) {
            return button;
        }
        wet::wet(
            pool,
            wet::From::Vessel,
            k.c.bg_accent,
            k.c.submit_fg,
            button,
        )
    }
}
