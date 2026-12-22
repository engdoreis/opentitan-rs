// Copyright (c) Douglas Reis.
// Licensed under the Apache License, Version 2.0, see LICENSE for details.
// SPDX-License-Identifier: Apache-2.0

use crate::MenuAction;
use bsp::voyager::Direction;
use embedded_graphics::{
    mono_font::{
        MonoTextStyle, MonoTextStyleBuilder,
        ascii::{FONT_8X13, FONT_8X13_BOLD},
    },
    pixelcolor::Rgb565,
    prelude::*,
    primitives::{PrimitiveStyleBuilder, Rectangle},
    text::Text,
};

/// Borrowed display usable as a `DrawTarget`, because `&mut D` is not one.
pub struct DisplayRef<'a, D>(pub &'a mut D);

impl<D: Dimensions> Dimensions for DisplayRef<'_, D> {
    fn bounding_box(&self) -> Rectangle {
        self.0.bounding_box()
    }
}

impl<D: DrawTarget<Color = Rgb565>> DrawTarget for DisplayRef<'_, D> {
    type Color = Rgb565;
    type Error = D::Error;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Rgb565>>,
    {
        self.0.draw_iter(pixels)
    }

    fn fill_contiguous<I>(&mut self, area: &Rectangle, colors: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Rgb565>,
    {
        self.0.fill_contiguous(area, colors)
    }

    fn fill_solid(&mut self, area: &Rectangle, color: Rgb565) -> Result<(), Self::Error> {
        self.0.fill_solid(area, color)
    }

    fn clear(&mut self, color: Rgb565) -> Result<(), Self::Error> {
        self.0.clear(color)
    }
}

enum View {
    Menu,
    /// A selected entry is showing its task screen. Modal: only Left leaves it.
    Task,
}

pub struct Screen<D> {
    pub display: D,
    selected: usize,
    view: View,
}

impl<D: DrawTarget<Color = Rgb565>> Screen<D> {
    pub fn new(display: D) -> Self {
        let mut s = Self {
            display,
            selected: 0,
            view: View::Menu,
        };
        s.draw_menu();
        s
    }

    /// Returns `Some(action)` when a menu item is confirmed; `None` otherwise,
    /// so the caller can `.await` the action asynchronously.
    pub fn update(&mut self, direction: Direction) -> Option<MenuAction> {
        match self.view {
            View::Menu => self.update_menu(direction),
            View::Task => {
                if direction == Direction::Left {
                    self.view = View::Menu;
                    self.draw_menu();
                }
                None
            }
        }
    }

    fn update_menu(&mut self, direction: Direction) -> Option<MenuAction> {
        match direction {
            Direction::Down => {
                if self.selected + 1 < MenuAction::ALL.len() {
                    self.selected += 1;
                }
                self.draw_menu();
                None
            }
            Direction::Up => {
                self.selected = self.selected.saturating_sub(1);
                self.draw_menu();
                None
            }
            Direction::Ok => {
                let action = MenuAction::ALL[self.selected];
                self.view = View::Task;
                Some(action)
            }
            Direction::Left | Direction::Right => {
                self.draw_menu();
                None
            }
        }
    }

    fn draw_menu(&mut self) {
        // FONT_8X13: height 13 px, baseline 10 px from top of glyph box.
        const TITLE_H: i32 = 15;
        const ITEM_H: i32 = 13;
        const ITEM_X: i32 = 4;
        // First item: 2 px gap below title bar, baseline = gap + baseline_offset.
        const ITEM_Y0: i32 = TITLE_H + 2 + 10;

        let _ = self.display.clear(Rgb565::WHITE);

        // Title bar: blue fill, bold white text.
        let bounds = self.display.bounding_box();
        let _ = Rectangle::new(
            bounds.top_left,
            Size::new(bounds.size.width, TITLE_H as u32),
        )
        .into_styled(
            PrimitiveStyleBuilder::new()
                .fill_color(Rgb565::BLUE)
                .build(),
        )
        .draw(&mut self.display);
        let _ = Text::new(
            "Main Menu",
            Point::new(ITEM_X, 11),
            MonoTextStyle::new(&FONT_8X13_BOLD, Rgb565::WHITE),
        )
        .draw(&mut self.display);

        // Menu items.
        let normal = MonoTextStyleBuilder::new()
            .font(&FONT_8X13)
            .text_color(Rgb565::RED)
            .background_color(Rgb565::WHITE)
            .build();
        let highlighted = MonoTextStyleBuilder::new()
            .font(&FONT_8X13)
            .text_color(Rgb565::BLUE)
            .background_color(Rgb565::new(51, 255, 51))
            .build();

        for (i, action) in MenuAction::ALL.iter().enumerate() {
            let style = if i == self.selected {
                highlighted
            } else {
                normal
            };
            let _ = Text::new(
                action.title(),
                Point::new(ITEM_X, ITEM_Y0 + i as i32 * ITEM_H),
                style,
            )
            .draw(&mut self.display);
        }
    }
}

/// Generates the `MenuAction` enum with `ALL` (a const slice of every variant
/// in declaration order) and `title()`.  Adding a menu item is a one-liner here.
#[macro_export]
macro_rules! define_menu {
    ($( $variant:ident => $title:literal ),+ $(,)?) => {
        #[derive(Debug, Copy, Clone, PartialEq)]
        pub enum MenuAction {
            $($variant),+
        }

        impl MenuAction {
            pub const ALL: &'static [MenuAction] = &[$( MenuAction::$variant ),+];

            pub fn title(self) -> &'static str {
                match self {
                    $(MenuAction::$variant => $title,)+
                }
            }
        }
    };
}
