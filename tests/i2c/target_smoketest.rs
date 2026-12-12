// Copyright (c) Douglas Reis.
// Licensed under the Apache License, Version 2.0, see LICENSE for details.
// SPDX-License-Identifier: Apache-2.0

#![cfg(any(target_arch = "riscv32", target_arch = "riscv64"))]
#![no_main]
#![no_std]

extern crate test_utils as _;
use bsp::earlgrey_es::*;
use bsp::prelude::*;
use core::fmt::Write;
use embedtrait::i2c::{Event, Target};
use hal::i2c::{Error as I2cError, Speed, TimingConfigBuilder};
use test_utils::test_main;

#[test_main]
fn test_main() -> bool {
    let uart0 = zermio::uart::Uart::new(zermio::earlgrey::UartOffset::Uart0 as u32);
    let mut uart = hal::uart::Uart::new(uart0, Silicon::PERIPHERAL_CLOCK_HZ, Silicon::BAUD);

    let pinmux = zermio::pinmux::Pinmux::new(zermio::earlgrey::PinmuxOffset::Pinmux as u32);
    let mut mux = hal::pinmux::Pinmux::new(pinmux);

    mux.select_output(PadOutput::Iob3, PeripheralOutput::I2c0Sda);
    mux.select_input(PadInput::Iob3, PeripheralInput::I2c0Sda);
    mux.select_output(PadOutput::Iob4, PeripheralOutput::I2c0Scl);
    mux.select_input(PadInput::Iob4, PeripheralInput::I2c0Scl);

    let _ = writeln!(uart, "I2c target test");

    let i2c0 = zermio::i2c::I2c::new(zermio::earlgrey::I2cOffset::I2c0 as u32);
    let i2c = hal::i2c::I2c::new(i2c0);
    let config = TimingConfigBuilder::new(Speed::Fast, Silicon::PERIPHERAL_CLOCK_HZ)
        .unwrap()
        .build()
        .unwrap();
    let mut host = i2c.into_host(config);
    let mut target = host.into_target(0x25, 0x7f);
    let _ = writeln!(uart, "I2c initialized");

    let mut res = true;
    res &= tx_rx_test(&mut uart, &mut target);

    let _ = writeln!(uart, "finished");
    res
}

fn tx_rx_test(uart: &mut hal::uart::Uart, i2c: &mut hal::i2c::I2cTarget) -> bool {
    let mut memory = [0x33u8; 32];
    for (i, byte) in memory.iter_mut().enumerate() {
        *byte = i as u8;
    }
    let mut addr = None;
    let mut empty_count = 0usize;
    loop {
        while let Some(evt) = i2c.next() {
            match evt {
                Event::Start => {}
                Event::Addr(a) => {}
                Event::Read => {
                    let _addr = addr.unwrap_or(0);
                    i2c.write(&memory[_addr..]).unwrap();
                }
                Event::Write(byte) => {
                    if let Some(_addr) = addr {
                        memory[_addr] = byte;
                        addr = Some((_addr + 1) % memory.len());
                    } else {
                        let _addr = byte as usize;
                        addr = Some(_addr);
                    }
                }
                Event::Stop => {
                    addr = None;
                    i2c.flush(true, false);
                }
                _ => {}
            }
        }
    }
}
