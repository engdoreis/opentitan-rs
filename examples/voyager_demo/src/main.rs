// Copyright (c) Douglas Reis.
// Licensed under the Apache License, Version 2.0, see LICENSE for details.
// SPDX-License-Identifier: Apache-2.0

#![cfg(any(target_arch = "riscv32", target_arch = "riscv64"))]
#![no_main]
#![no_std]

mod aes_demo;
mod channel;
mod credits;
mod executor;
mod joystick;
mod screen;
mod timer;

use aes_demo::aes_demo;
use credits::credits;

use bsp::earlgrey_es::*;
use bsp::prelude::*;
use bsp::voyager::Direction;
use channel::{Channel, Receiver, Sender};
use core::{cell::RefCell, fmt::Write, pin::pin};
use embedded_graphics::{
    image::{Image, ImageRaw, ImageRawLE},
    mono_font::{MonoTextStyle, ascii::FONT_8X13_BOLD},
    pixelcolor::Rgb565,
    prelude::*,
    text::Text,
};
use embedded_hal::delay::DelayNs;
use riscv::delay::McycleDelay;
use riscv_rt::entry;

define_menu! {
    AesDemo    => "Aes demo",
    SecureBoot => "Secure-boot",
    CTAP       => "CTAP",
    TPM        => "TPM",
    SelfTest   => "Self-test",
    Credits    => "Credits",
}

fn not_implemented<D: DrawTarget<Color = Rgb565>>(
    _board: &Board,
    display: &mut D,
) -> Option<Direction> {
    let body = MonoTextStyle::new(&FONT_8X13_BOLD, Rgb565::RED);
    let _ = display.clear(Rgb565::WHITE);
    let _ = Text::new("unimplemented", Point::new(20, 50), body).draw(display);
    let _ = Text::new("Left to go back", Point::new(15, 90), body).draw(display);
    None
}

fn secure_boot<D: DrawTarget<Color = Rgb565>>(board: &Board, display: &mut D) -> Option<Direction> {
    not_implemented(board, display)
}

fn ctap<D: DrawTarget<Color = Rgb565>>(board: &Board, display: &mut D) -> Option<Direction> {
    not_implemented(board, display)
}

fn tpm<D: DrawTarget<Color = Rgb565>>(board: &Board, display: &mut D) -> Option<Direction> {
    not_implemented(board, display)
}

fn self_test<D: DrawTarget<Color = Rgb565>>(board: &Board, display: &mut D) -> Option<Direction> {
    not_implemented(board, display)
}

async fn run_action<D: DrawTarget<Color = Rgb565>>(
    board: &Board,
    action: MenuAction,
    receiver: &mut Receiver<'_, Direction>,
    display: &mut D,
) -> Option<Direction> {
    match action {
        MenuAction::AesDemo => aes_demo(board, receiver, display).await,
        MenuAction::SecureBoot => secure_boot(board, display),
        MenuAction::CTAP => ctap(board, display),
        MenuAction::TPM => tpm(board, display),
        MenuAction::SelfTest => self_test(board, display),
        MenuAction::Credits => credits(board, display).await,
    }
}

/// Board peripherals shared by all tasks. Each peripheral sits in its own
/// `RefCell`, so tasks can hold different peripherals across `.await` points.
pub struct Board {
    pub uart0: RefCell<hal::Uart>,
    pub i2c: RefCell<hal::I2cHost>,
    pub led_status: RefCell<bsp::voyager::Led2>,
    pub joystick: RefCell<bsp::voyager::Joystick>,
    pub display: RefCell<bsp::voyager::Display>,
}

#[entry]
fn main() -> ! {
    let mut delay = McycleDelay::new(Silicon::CPU_CLOCK_HZ);
    let mut board = bsp::Voyager::new();
    board.enable_joystick_irq();
    let _ = writeln!(board.uart0, "Board initialized");

    board.display.set_offset(0, 0);
    board.display.clear(Rgb565::WHITE).unwrap();

    let image_raw: ImageRawLE<Rgb565> =
        ImageRaw::new(include_bytes!("../../resources/opentitan.rgb565"), 160);
    let image: Image<_> = Image::new(&image_raw, Point::new(0, 0));

    image.draw(&mut board.display).unwrap();

    let style = MonoTextStyle::new(&FONT_8X13_BOLD, Rgb565::BLUE);
    Text::new("Successful boot", Point::new(15, 115), style)
        .draw(&mut board.display)
        .unwrap();
    delay.delay_ms(1000);
    board.display.clear(Rgb565::WHITE).unwrap();

    let channel: Channel<Direction> = channel::Channel::new();
    let action_channel: Channel<LedAction> = channel::Channel::new();

    timer::AsyncTimer::init(board.timer.into_raw());

    let board = Board {
        uart0: RefCell::new(board.uart0),
        i2c: RefCell::new(board.i2c),
        led_status: RefCell::new(board.led_status),
        joystick: RefCell::new(board.joystick),
        display: RefCell::new(board.display),
    };

    let btn_r_task = pin!(btn_task(&board, channel.get_sender()));
    let led_r_task = pin!(led_task(&board, action_channel.get_receiver()));
    let screen_r_task = pin!(screen_task(
        &board,
        channel.get_receiver(),
        action_channel.get_sender(),
    ));

    executor::run(&mut [led_r_task, btn_r_task, screen_r_task]);
}

async fn btn_task(board: &Board, sender: channel::Sender<'_, Direction>) {
    let debounce = bsp::voyager::Duration::from_millis(50);
    let mut js = board.joystick.borrow_mut();
    let mut btn = joystick::Button::new(&mut js);
    loop {
        let dir = btn.wait_for_event(joystick::Event::Press).await;
        timer::delay(debounce).await;
        _ = btn.wait_for_event(joystick::Event::Release(dir)).await;
        sender.send(dir);
    }
}

use embedded_hal::digital::OutputPin;
use futures::FutureExt;
use screen::Screen;

#[derive(Debug, Copy, Clone, PartialEq)]
pub enum LedAction {
    On,
    Off,
    Blink,
}

async fn led_task(board: &Board, mut receiver: Receiver<'_, LedAction>) {
    let mut led = board.led_status.borrow_mut();
    enum State {
        Blinking(bool),
        On,
        Off,
    }
    let mut state = State::Blinking(true);
    let led_blink_period = bsp::voyager::Duration::from_millis(400);
    loop {
        match state {
            State::On => {
                led.set_high().unwrap();
            }
            State::Off => {
                led.set_low().unwrap();
            }
            State::Blinking(on) => {
                if on {
                    led.set_high().unwrap();
                } else {
                    led.set_low().unwrap();
                }
                state = State::Blinking(!on);
            }
        }

        futures::select_biased! {
            signal = receiver.receive().fuse() => {
                state = match signal {
                    LedAction::On => State::On,
                    LedAction::Off => State::Off,
                    LedAction::Blink => State::Blinking(true),
                };
            }
            _ = timer::delay(led_blink_period).fuse() => {
            }
        }
    }
}

async fn screen_task(
    board: &Board,
    mut receiver: Receiver<'_, Direction>,
    sender: Sender<'_, LedAction>,
) {
    sender.send(LedAction::Blink);
    let mut display = board.display.borrow_mut();
    let mut screen = Screen::new(screen::DisplayRef(&mut *display));
    loop {
        let direction = receiver.receive().await;
        if let Some(action) = screen.update(direction) {
            if let Some(dir) = run_action(board, action, &mut receiver, &mut screen.display).await {
                screen.update(dir);
            }
        }
    }
}
