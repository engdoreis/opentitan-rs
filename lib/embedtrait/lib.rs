// Copyright (c) Douglas Reis.
// Licensed under the Apache License, Version 2.0, see LICENSE for details.
// SPDX-License-Identifier: Apache-2.0

#![no_std]

pub mod pinmux;
pub use pinmux::*;

pub mod spi_host;
pub use spi_host::*;

pub mod i2c;
pub use i2c::*;

pub mod timer;
pub use timer::*;
