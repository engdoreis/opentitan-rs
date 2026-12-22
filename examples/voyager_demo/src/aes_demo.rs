// Copyright (c) Douglas Reis.
// Licensed under the Apache License, Version 2.0, see LICENSE for details.
// SPDX-License-Identifier: Apache-2.0

use crate::channel::Receiver;
use bsp::voyager::Direction;
use embedded_graphics::{
    image::{Image, ImageRaw, ImageRawLE},
    mono_font::{
        MonoTextStyleBuilder,
        ascii::{FONT_6X10, FONT_8X13_BOLD, FONT_9X15_BOLD},
    },
    pixelcolor::Rgb565,
    prelude::*,
    text::Text,
};
use futures::FutureExt;
use hal::aes;

pub async fn aes_demo<D: DrawTarget<Color = Rgb565>>(
    _board: &crate::Board,
    receiver: &mut Receiver<'_, Direction>,
    display: &mut D,
) -> Option<Direction> {
    use heapless::String;
    let mut s: String<40> = String::new();

    loop {
        let _ = display.clear(Rgb565::WHITE);

        const WIDTH: usize = 80;
        const HEIGHT: usize = 95;
        let raw_data = include_bytes!("../images/tux_80_95.bmp565");
        let header = MonoTextStyleBuilder::new()
            .font(&FONT_8X13_BOLD)
            .background_color(Rgb565::BLUE)
            .text_color(Rgb565::WHITE)
            .build();

        let body = MonoTextStyleBuilder::new()
            .font(&FONT_6X10)
            .background_color(Rgb565::WHITE)
            .text_color(Rgb565::BLUE)
            .build();

        let counter = MonoTextStyleBuilder::new()
            .font(&FONT_9X15_BOLD)
            .background_color(Rgb565::BLACK)
            .text_color(Rgb565::WHITE)
            .build();

        let _ = Text::new("   ECB       CBC     ", Point::new(0, 9), header).draw(display);

        let mut draw_by_line = |x_offset: i32, y_offset: i32| {
            for y in 0..HEIGHT {
                let row = &raw_data[y * WIDTH * 2..][..WIDTH * 2];
                let image_raw: ImageRawLE<Rgb565> = ImageRaw::new(row, WIDTH as u32);
                let image: Image<_> =
                    Image::new(&image_raw, Point::new(x_offset, y_offset + y as i32));
                let _ = image.draw(display);
            }
        };

        draw_by_line(0i32, 10);
        draw_by_line(WIDTH as i32, 10);

        let _ = Text::new(
            "Tux will be encrypted",
            Point::new(1, HEIGHT as i32 + 10 + 8),
            body,
        )
        .draw(display);
        let _ = Text::new(
            "with OpenTitan AES ",
            Point::new(1, HEIGHT as i32 + 10 + 9 * 2),
            body,
        )
        .draw(display);

        for i in (1..=5).rev() {
            let _ = core::fmt::write(&mut s, format_args!("{}", i));
            let _ = Text::new(
                &s,
                Point::new(
                    bsp::voyager::DISPLAY_WIDTH as i32 / 2 - 5,
                    bsp::voyager::DISPLAY_HEIGHT as i32 / 2,
                ),
                counter,
            )
            .draw(display);
            s.clear();
            crate::timer::delay(bsp::voyager::Duration::from_secs(1)).await;
        }

        let mut encrypt_and_show = |aes: &mut aes::Aes, x_offset: i32, y_offset: i32| {
            for y in 0..HEIGHT {
                let row = &raw_data[y * WIDTH * 2..][..WIDTH * 2];
                for (i, block) in row.chunks(16).enumerate() {
                    let mut cipher = [0u8; 16];
                    aes.load(block.try_into().unwrap());
                    aes.read(&mut cipher);

                    let image_cipher: ImageRawLE<Rgb565> = ImageRaw::new(&cipher, 8u32);
                    let image: Image<_> = Image::new(
                        &image_cipher,
                        Point::new(x_offset + i as i32 * 8, y_offset + y as i32),
                    );
                    let _ = image.draw(display);
                }
            }
        };

        const KEY_SHARE: [u8; 32] = [
            0x0f, 0x1f, 0x2f, 0x3F, 0x4f, 0x5f, 0x6f, 0x7f, 0x8f, 0x9f, 0xaf, 0xbf, 0xcf, 0xdf,
            0xef, 0xff, 0x0a, 0x1a, 0x2a, 0x3a, 0x4a, 0x5a, 0x6a, 0x7a, 0x8a, 0x9a, 0xaa, 0xba,
            0xca, 0xda, 0xea, 0xfa,
        ];
        const KEY: [u8; 32] = [
            0x60, 0x3d, 0xeb, 0x10, 0x15, 0xca, 0x71, 0xbe, 0x2b, 0x73, 0xae, 0xf0, 0x85, 0x7d,
            0x77, 0x81, 0x1f, 0x35, 0x2c, 0x07, 0x3b, 0x61, 0x08, 0xd7, 0x2d, 0x98, 0x10, 0xa3,
            0x09, 0x14, 0xdf, 0xf4,
        ];

        let aes_periph = zermio::aes::Aes::new(zermio::earlgrey::AesOffset::Aes as u32);
        let config = aes::Config::default();
        let mut aes = aes::Aes::new(aes_periph, config);

        let key = aes::Key::from_key_256(KEY, KEY_SHARE);

        aes.start_encrypt(aes::Mode::Ecb, &key);
        let t0 = riscv::register::mcycle::read64();
        encrypt_and_show(&mut aes, 0i32, 10);
        let cycles = riscv::register::mcycle::read64().wrapping_sub(t0);
        aes.stop();

        aes.start_encrypt(aes::Mode::Cbc(&[0u32; 4]), &key);
        encrypt_and_show(&mut aes, WIDTH as i32, 10);
        aes.stop();

        let _ = core::fmt::write(
            &mut s,
            format_args!("Encrypted in {} Mi cycles   ", cycles / 1_000_000),
        );
        let _ = Text::new(&s, Point::new(1, HEIGHT as i32 + 10 + 8), body).draw(display);
        s.clear();
        let _ = core::fmt::write(
            &mut s,
            format_args!("or {} ms @ 100 MHz      ", cycles / 100_000),
        );
        let _ = Text::new(&s, Point::new(1, HEIGHT as i32 + 10 + 9 * 2 + 1), body).draw(display);
        s.clear();

        futures::select_biased! {
            dir = receiver.receive().fuse() => {
                match dir {
                    Direction::Left => return Some(dir),
                    _ => (),
                }
            },
            _ = crate::timer::delay(bsp::voyager::Duration::from_secs(5)).fuse() => ()
        }
    }
}
