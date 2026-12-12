// Copyright (c) Douglas Reis.
// Licensed under the Apache License, Version 2.0, see LICENSE for details.
// SPDX-License-Identifier: Apache-2.0

pub mod host;
pub use host::*;

pub mod target;
pub use target::*;

use crate::{HalError, HalResult};

/// I2C block with bus timing configured but no mode selected.
/// Use [`I2c::into_host`] or [`I2c::into_target`] to pick a mode.
pub struct I2c {
    regs: zermio::i2c::I2c,
}

impl I2c {
    /// Program the bus timing, which is used by both host and target modes.
    #[inline]
    pub fn new(mut regs: zermio::i2c::I2c, config: Config) -> Self {
        regs.timing0.write(|t| {
            t.thigh().write(config.scl_time_high_cycles as u32);
            t.tlow().write(config.scl_time_low_cycles as u32);
        });
        regs.timing1.write(|t| {
            t.t_r().write(config.rise_cycles as u32);
            t.t_f().write(config.fall_cycles as u32);
        });
        regs.timing2.write(|t| {
            t.tsu_sta().write(config.start_signal_setup_cycles as u32);
            t.thd_sta().write(config.start_signal_hold_cycles as u32);
        });
        regs.timing3.write(|t| {
            t.tsu_dat().write(config.data_signal_setup_cycles as u32);
            t.thd_dat().write(config.data_signal_hold_cycles as u32);
        });
        regs.timing4.write(|t| {
            t.tsu_sto().write(config.stop_signal_setup_cycles as u32);
            t.t_buf().write(config.stop_signal_hold_cycles as u32);
        });
        Self { regs }
    }

    // `into_host` and `into_target` live in `host.rs` and `target.rs` so that each mode type
    // can only be constructed by its own conversion function.

    /// Give back the underlying registers.
    #[inline]
    pub fn release(self) -> zermio::i2c::I2c {
        self.regs
    }
}

/// Reset all the FIFOs of the I2C block.
#[inline]
fn reset_fifos(regs: &mut zermio::i2c::I2c) {
    regs.fifo_ctrl
        .all_fields()
        .write(regs.fifo_ctrl.all_fields().max())
        .commit();
}

#[inline]
fn enable_host(regs: &mut zermio::i2c::I2c, enable: bool) {
    regs.ctrl.fetch().enablehost().assign(enable).commit();
}

#[inline]
fn enable_target(regs: &mut zermio::i2c::I2c, enable: bool) {
    regs.ctrl.fetch().enabletarget().assign(enable).commit();
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    BusBusy,
    Nack,
}

/// The lowest-speed I2C device expected on the bus, per table 10 of the I2C specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speed {
    Standard,
    Fast,
    FastPlus,
}

impl Speed {
    #[inline]
    fn khz(self) -> u32 {
        match self {
            Speed::Standard => 100,
            Speed::Fast => 400,
            Speed::FastPlus => 1000,
        }
    }

    #[inline]
    fn max_bus_rise_fall_nanos(self) -> (u32, u32) {
        match self {
            Speed::Standard => (1000, 300),
            Speed::Fast => (300, 300),
            Speed::FastPlus => (120, 120),
        }
    }
}

/// Computed TIMING0-4 register values, in clock cycles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Config {
    pub scl_time_high_cycles: u16,
    pub scl_time_low_cycles: u16,
    pub rise_cycles: u16,
    pub fall_cycles: u16,
    pub start_signal_setup_cycles: u16,
    pub start_signal_hold_cycles: u16,
    pub data_signal_setup_cycles: u16,
    pub data_signal_hold_cycles: u16,
    pub stop_signal_setup_cycles: u16,
    pub stop_signal_hold_cycles: u16,
}

#[inline]
fn round_up_divide(a: u32, b: u32) -> HalResult<u16> {
    if b == 0 {
        return Err(HalError::BadClock);
    }
    if a == 0 {
        return Ok(0);
    }
    u16::try_from((a - 1) / b + 1).map_err(|_| HalError::BadClock)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimingConfigBuilder {
    pub speed: Speed,
    pub clock_period_nanos: u32,
    pub sda_rise_nanos: u32,
    pub sda_fall_nanos: u32,
    pub scl_period_nanos: u32,
}

impl TimingConfigBuilder {
    #[inline]
    pub fn new(speed: Speed, clock_freq_hz: u32) -> HalResult<Self> {
        if clock_freq_hz == 0 {
            return Err(HalError::BadClock);
        }
        let (sda_rise_nanos, sda_fall_nanos) = speed.max_bus_rise_fall_nanos();
        Ok(Self {
            speed,
            clock_period_nanos: 1_000_000_000_u32.div_ceil(clock_freq_hz),
            sda_rise_nanos,
            sda_fall_nanos,
            scl_period_nanos: 0,
        })
    }

    #[inline]
    fn default_timing_for_speed(speed: Speed, clock_period_nanos: u32) -> HalResult<Config> {
        let (high, low, start_setup, start_hold, data_setup, stop_setup, stop_hold) = match speed {
            Speed::Standard => (4000, 4700, 4700, 4000, 250, 4000, 4700),
            Speed::Fast => (600, 1300, 600, 600, 100, 600, 1300),
            Speed::FastPlus => (260, 500, 260, 260, 50, 260, 500),
        };

        Ok(Config {
            scl_time_high_cycles: round_up_divide(high, clock_period_nanos)?,
            scl_time_low_cycles: round_up_divide(low, clock_period_nanos)?,
            start_signal_setup_cycles: round_up_divide(start_setup, clock_period_nanos)?,
            start_signal_hold_cycles: round_up_divide(start_hold, clock_period_nanos)?,
            data_signal_setup_cycles: round_up_divide(data_setup, clock_period_nanos)?,
            data_signal_hold_cycles: 1,
            stop_signal_setup_cycles: round_up_divide(stop_setup, clock_period_nanos)?,
            stop_signal_hold_cycles: round_up_divide(stop_hold, clock_period_nanos)?,
            ..Default::default()
        })
    }

    /// Port of `dif_i2c_compute_timing`:
    /// <github.com/lowRISC/opentitan/blob/earlgrey_es_sival/sw/device/lib/dif/dif_i2c.c>
    #[inline]
    pub fn build(self) -> HalResult<Config> {
        if self.clock_period_nanos == 0 {
            return Err(HalError::BadClock);
        }

        let mut config = Self::default_timing_for_speed(self.speed, self.clock_period_nanos)?;

        config.rise_cycles = round_up_divide(self.sda_rise_nanos, self.clock_period_nanos)?;
        config.fall_cycles = round_up_divide(self.sda_fall_nanos, self.clock_period_nanos)?;

        const NANOS_PER_KBAUD: u32 = 1_000_000;
        let slowest_scl_period_nanos = NANOS_PER_KBAUD / self.speed.khz();
        let scl_period_nanos = self.scl_period_nanos.max(slowest_scl_period_nanos);
        let scl_period_cycles = round_up_divide(scl_period_nanos, self.clock_period_nanos)?;

        // Lengthen the SCL high period to accommodate the desired SCL period.
        let lengthened_high_cycles = scl_period_cycles as i32
            - config.scl_time_low_cycles as i32
            - config.rise_cycles as i32
            - config.fall_cycles as i32;
        if lengthened_high_cycles > config.scl_time_high_cycles as i32 {
            config.scl_time_high_cycles =
                u16::try_from(lengthened_high_cycles).map_err(|_| HalError::BadClock)?;
        }

        Ok(config)
    }
}
