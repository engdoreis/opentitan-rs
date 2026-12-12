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
use embedded_hal::delay::DelayNs;
use embedtrait::i2c::{Action, Host};
use hal::HalError;
use hal::i2c::{Error as I2cError, Speed, TimingConfigBuilder};
use riscv::delay::McycleDelay;
use test_utils::test_main;

#[test_main]
fn test_main() -> bool {
    // let peri = unsafe { zermio::earlgrey::Peripherals::steal() };
    let uart0 = zermio::uart::Uart::new(zermio::earlgrey::UartOffset::Uart0 as u32);
    let mut uart = hal::uart::Uart::new(uart0, Silicon::PERIPHERAL_CLOCK_HZ, Silicon::BAUD);

    let pinmux = zermio::pinmux::Pinmux::new(zermio::earlgrey::PinmuxOffset::Pinmux as u32);
    let mut mux = hal::pinmux::Pinmux::new(pinmux);

    mux.select_output(PadOutput::Iob3, PeripheralOutput::I2c0Sda);
    mux.select_input(PadInput::Iob3, PeripheralInput::I2c0Sda);
    mux.select_output(PadOutput::Iob4, PeripheralOutput::I2c0Scl);
    mux.select_input(PadInput::Iob4, PeripheralInput::I2c0Scl);

    let _ = writeln!(uart, "I2c test");

    let i2c0 = zermio::i2c::I2c::new(zermio::earlgrey::I2cOffset::I2c0 as u32);
    let config = TimingConfigBuilder::new(Speed::Fast, Silicon::PERIPHERAL_CLOCK_HZ)
        .unwrap()
        .build()
        .unwrap();
    let mut host = hal::i2c::I2c::new(i2c0, config).into_host();
    let _ = writeln!(uart, "I2c initialized");

    let mut res = true;
    res &= tx_rx_test(&mut uart, &mut host);

    let _ = writeln!(uart, "finished");
    res
}

fn tx_rx_test(uart: &mut hal::uart::Uart, i2c: &mut hal::i2c::I2cHost) -> bool {
    let mut delay = McycleDelay::new(Silicon::CPU_CLOCK_HZ);
    let pattern = [0x55; 8];
    let mem_addr = 0x00;
    // let dev_addr = 0xA0 >> 1;
    let dev_addr = 0x25;

    let _ = i2c
        .transfer(&mut [
            Action::Start,
            Action::Addr(dev_addr),
            Action::Write(&[0x02]),
            Action::Write(&[0x07]),
            Action::Stop,
        ])
        .unwrap_or_else(|e| {
            panic!("Error in transaction: {e:?}");
        });

    let _ = i2c
        .transfer(&mut [
            Action::Start,
            Action::Addr(dev_addr),
            Action::Write(&[0x00]),
            Action::Write(&[0x02]),
            Action::Stop,
        ])
        .unwrap_or_else(|e| {
            panic!("Error in transaction: {e:?}");
        });

    // wait_epprom_busy(i2c, dev_addr);
    //
    // i2c.transfer(&mut [
    //     Action::Start,
    //     Action::Addr(dev_addr),
    //     Action::Write(&[mem_addr]),
    //     Action::Start,
    //     Action::Addr(dev_addr),
    //     Action::Read(&mut read),
    //     Action::Stop,
    // ])
    // .unwrap_or_else(|e| {
    //     panic!("Error in transaction: {e:?}");
    // });
    //

    true
}

fn wait_epprom_busy(i2c: &mut hal::i2c::I2cHost, addr: u16) {
    let mem = [0u8; 1];
    loop {
        match i2c.transfer(&mut [
            Action::Start,
            Action::Addr(addr),
            Action::Write(&mem),
            Action::Stop,
        ]) {
            Ok(()) => return,
            Err(HalError::I2c(I2cError::Nack)) => continue,
            Err(e) => panic!("Error in transaction: {e:?}"),
        }
    }
}
