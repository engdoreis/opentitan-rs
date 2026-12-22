// Copyright (c) Douglas Reis.
// Licensed under the Apache License, Version 2.0, see LICENSE for details.
// SPDX-License-Identifier: Apache-2.0

#![allow(dead_code)] // EEPROM item types are not used by the demo yet.

use bsp::voyager::Direction;
use core::fmt::Write;
use embedded_graphics::{
    image::{Image, ImageRaw, ImageRawLE},
    mono_font::{MonoTextStyleBuilder, ascii::FONT_8X13_BOLD},
    pixelcolor::{Rgb565, raw::RawU16},
    prelude::*,
    text::{Alignment, Text},
};
use zerocopy::{IntoBytes, KnownLayout, TryFromBytes};

const EEPROM_I2C_ADDR: u8 = 0xA0 >> 1;

pub async fn credits<D: DrawTarget<Color = Rgb565>>(
    board: &crate::Board,
    display: &mut D,
) -> Option<Direction> {
    let _ = display.clear(Rgb565::WHITE);

    let show_exit_text = |display: &mut D| {
        let style = MonoTextStyleBuilder::new()
            .font(&FONT_8X13_BOLD)
            .background_color(Rgb565::WHITE)
            .text_color(Rgb565::new(96, 96, 96))
            .build();

        let center = bsp::voyager::DISPLAY_WIDTH as i32 / 2;
        let _ = Text::with_alignment(
            "(Move stick to exit)",
            Point::new(center, bsp::voyager::DISPLAY_HEIGHT as i32 - 5),
            style,
            Alignment::Center,
        )
        .draw(display);
    };

    let image_raw: ImageRawLE<Rgb565> = ImageRaw::new(
        include_bytes!("../../resources/logo-opentitan-black.bmp565"),
        160,
    );

    match Eeprom::try_from(&mut *board.i2c.borrow_mut(), EEPROM_I2C_ADDR) {
        Ok(mut eeprom) => {
            while let Some(item) = eeprom.next() {
                match item {
                    Renderable::OtImage(data) => {
                        let image: Image<_> =
                            Image::new(&image_raw, Point::new(data.posx as i32, data.posy as i32));
                        let _ = image.draw(display);
                    }
                    Renderable::TextItem(_) => {}
                    Renderable::PositionedText(_) => {}
                    Renderable::ColoredText(data) => {
                        let color = MonoTextStyleBuilder::new()
                            .font(&FONT_8X13_BOLD)
                            .background_color(Rgb565::from(RawU16::new(data.bg_color)))
                            .text_color(Rgb565::from(RawU16::new(data.fg_color)))
                            .build();

                        let Some(Ok(s)) = data
                            .string
                            .get(..data.len as usize)
                            .map(core::str::from_utf8)
                        else {
                            continue; // Skip items with a bad length or non-UTF-8 text.
                        };

                        let _ = Text::new(
                            s,
                            Point::new(data.posx as i32, data.posy as i32 + 10),
                            color,
                        )
                        .draw(display);
                    }
                }
            }
            show_exit_text(display);
            return None;
        }
        Err(e) => {
            let _ = writeln!(board.uart0.borrow_mut(), "{e}");
        }
    }

    let image: Image<_> = Image::new(&image_raw, Point::new(0, 0));
    let _ = image.draw(display);

    let body = MonoTextStyleBuilder::new()
        .font(&FONT_8X13_BOLD)
        .background_color(Rgb565::WHITE)
        .text_color(Rgb565::BLUE)
        .build();

    let start = image.bounding_box().size.height as i32;
    let center = bsp::voyager::DISPLAY_WIDTH as i32 / 2;
    let _ = Text::with_alignment(
        "the first opensource",
        Point::new(center, start + 15),
        body,
        Alignment::Center,
    )
    .draw(display);
    let _ = Text::with_alignment(
        "Root of Trust",
        Point::new(center, start + 30),
        body,
        Alignment::Center,
    )
    .draw(display);
    let _ = Text::with_alignment(
        "Visit:",
        Point::new(center, start + 45),
        body,
        Alignment::Center,
    )
    .draw(display);
    let _ = Text::with_alignment(
        "www.opentitan.org",
        Point::new(center, start + 60),
        body,
        Alignment::Center,
    )
    .draw(display);

    show_exit_text(display);
    None
}

/// Maximum length of a string stored in an EEPROM item.
pub const MAX_STRING_SIZE: usize = 190;

#[derive(Clone, Copy, Debug, PartialEq, Eq, TryFromBytes, IntoBytes, KnownLayout)]
#[repr(C, packed)]
pub struct EepromHeader {
    pub header: [u8; 2],
    pub version: u8,
    pub item_count: u8,
}

impl EepromHeader {
    pub fn valid(&self) -> Result<(), &'static str> {
        if self.header != [0xa9, 0x55] {
            return Err("Header magic number not valid");
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, TryFromBytes, IntoBytes, KnownLayout)]
#[repr(C, packed)]
pub struct OtImageData {
    pub posx: u8,
    pub posy: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, TryFromBytes, IntoBytes, KnownLayout)]
#[repr(C, packed)]
pub struct TextItemData {
    pub len: u8,
    pub string: [u8; MAX_STRING_SIZE],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, TryFromBytes, IntoBytes, KnownLayout)]
#[repr(C, packed)]
pub struct PositionedTextData {
    pub posx: u8,
    pub posy: u8,
    pub len: u8,
    pub string: [u8; MAX_STRING_SIZE],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, TryFromBytes, IntoBytes, KnownLayout)]
#[repr(C, packed)]
pub struct ColoredTextData {
    pub posx: u8,
    pub posy: u8,
    pub bg_color: u16,
    pub fg_color: u16,
    pub len: u8,
    pub string: [u8; MAX_STRING_SIZE],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Renderable {
    OtImage(OtImageData),
    TextItem(TextItemData),
    PositionedText(PositionedTextData),
    ColoredText(ColoredTextData),
}

use core::mem::size_of;
impl Renderable {
    /// Size of the item as stored in the EEPROM: one type byte plus the payload.
    fn size(&self) -> usize {
        1 + match self {
            Self::OtImage(_) => size_of::<OtImageData>(),
            Self::TextItem(_) => size_of::<TextItemData>(),
            Self::PositionedText(data) => {
                size_of::<PositionedTextData>() - MAX_STRING_SIZE + data.len as usize
            }
            Self::ColoredText(data) => {
                size_of::<ColoredTextData>() - MAX_STRING_SIZE + data.len as usize
            }
        }
    }
}
impl TryFrom<&[u8]> for Renderable {
    type Error = u8;
    fn try_from(data: &[u8]) -> Result<Self, Self::Error> {
        // The buffer is sized for the largest item, so parse only the prefix
        // that belongs to this item and ignore the trailing bytes.
        let (&kind, payload) = data.split_first().ok_or(0xff)?;
        // Each struct has its own zerocopy error type, so map errors per arm.
        fn parse<T: TryFromBytes>(payload: &[u8], kind: u8) -> Result<T, u8> {
            T::try_read_from_prefix(payload)
                .map(|(v, _)| v)
                .map_err(|_| kind)
        }
        Ok(match kind {
            0 => Self::OtImage(parse(payload, kind)?),
            1 => Self::TextItem(parse(payload, kind)?),
            2 => Self::PositionedText(parse(payload, kind)?),
            3 => Self::ColoredText(parse(payload, kind)?),
            other => return Err(other),
        })
    }
}

// derive_more's Debug is only used here for `#[debug(skip)]`; it can't be used
// on the packed structs above because it takes references to unaligned fields.
#[derive(derive_more::Debug)]
struct Eeprom<'a, T> {
    #[debug(skip)]
    i2c: &'a mut T,
    addr: u8,
    offset: u32,
    items_count: u32,
}

use embedtrait::{Action, Host};
impl<'a, T: Host> Eeprom<'a, T> {
    pub fn try_from(i2c: &'a mut T, addr: u8) -> Result<Self, &'static str> {
        let mut buffer = [0u8; core::mem::size_of::<EepromHeader>()];
        Self::read(i2c, addr, 0, &mut buffer)?;
        let header =
            EepromHeader::try_read_from_bytes(&buffer).map_err(|_| "Can't parse header")?;
        header.valid()?;

        Ok(Self {
            i2c,
            addr,
            offset: core::mem::size_of::<EepromHeader>() as u32,
            items_count: header.item_count as u32,
        })
    }

    fn read(i2c: &mut T, bus_addr: u8, offset: u8, buffer: &mut [u8]) -> Result<(), &'static str> {
        i2c.transfer(&mut [
            Action::Start,
            Action::Addr(bus_addr as u16),
            Action::Write(&[offset]),
            Action::Start,
            Action::Addr(bus_addr as u16),
            Action::Read(buffer),
            Action::Stop,
        ])
        .map_err(|_| "Error to read")?;
        Ok(())
    }
}

impl<T: Host> core::iter::Iterator for Eeprom<'_, T> {
    type Item = Renderable;
    fn next(&mut self) -> Option<Self::Item> {
        if self.items_count < 1 {
            return None;
        }

        // One type byte plus the largest payload.
        let mut buffer = [0u8; 1 + core::mem::size_of::<ColoredTextData>()];
        Self::read(self.i2c, self.addr, self.offset as u8, &mut buffer).ok()?;
        let item = Renderable::try_from(&buffer[..]).unwrap_or_else(|_| panic!("{:?}", buffer));
        self.items_count -= 1;
        self.offset += item.size() as u32;
        Some(item)
    }
}
