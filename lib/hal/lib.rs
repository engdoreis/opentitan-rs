// Copyright (c) Douglas Reis.
// Licensed under the Apache License, Version 2.0, see LICENSE for details.
// SPDX-License-Identifier: Apache-2.0

#![no_std]

pub mod aes;
pub mod embedded_hal;
pub mod gpio;
pub mod i2c;
pub mod pinmux;
pub mod plic;
pub mod rv_core_ibex;
pub mod rv_timer;
pub mod spi_host;
pub mod uart;

pub use aes::Aes;
pub use gpio::*;
pub use i2c::{Error as I2cError, I2c, I2cHost, I2cTarget};
pub use pinmux::*;
pub use plic::*;
pub use rv_core_ibex::*;
pub use rv_timer::*;
pub use spi_host::*;
pub use uart::*;

pub type HalResult<T> = Result<T, HalError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HalError {
    Spi(SpiError),
    I2c(i2c::Error),
    ConfigInvalid,
    BadClock,
    BadSize,
    NotSupported,
    InvalidVariant,
}

impl From<SpiError> for HalError {
    fn from(err: SpiError) -> Self {
        HalError::Spi(err)
    }
}

impl From<i2c::Error> for HalError {
    fn from(err: i2c::Error) -> Self {
        HalError::I2c(err)
    }
}
