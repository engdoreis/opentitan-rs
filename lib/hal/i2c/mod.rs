// Copyright (c) Douglas Reis.
// Licensed under the Apache License, Version 2.0, see LICENSE for details.
// SPDX-License-Identifier: Apache-2.0

pub mod host;
pub use host::*;

pub mod target;
use crate::{HalError, HalResult};
pub use target::*;

pub struct RawState;
pub struct HostState;
pub struct TargetState;

pub struct I2c<S = RawState> {
    regs: zermio::i2c::I2c,
    event_queue: heapless::spsc::Queue<embedtrait::i2c::Event, 4>,
    target_is_read: bool,
    _phantom: core::marker::PhantomData<S>,
}

impl I2c<RawState> {
    #[inline]
    pub fn new(regs: zermio::i2c::I2c) -> Self {
        Self {
            regs,
            event_queue: heapless::spsc::Queue::new(),
            target_is_read: false,
            _phantom: core::marker::PhantomData,
        }
    }
}

impl<S> I2c<S> {
    pub fn into_host(mut self, config: Config) -> I2c<HostState> {
        self.regs.timing0.write(|t| {
            t.thigh().write(config.scl_time_high_cycles as u32);
            t.tlow().write(config.scl_time_low_cycles as u32);
        });
        self.regs.timing1.write(|t| {
            t.t_r().write(config.rise_cycles as u32);
            t.t_f().write(config.fall_cycles as u32);
        });
        self.regs.timing2.write(|t| {
            t.tsu_sta().write(config.start_signal_setup_cycles as u32);
            t.thd_sta().write(config.start_signal_hold_cycles as u32);
        });
        self.regs.timing3.write(|t| {
            t.tsu_dat().write(config.data_signal_setup_cycles as u32);
            t.thd_dat().write(config.data_signal_hold_cycles as u32);
        });
        self.regs.timing4.write(|t| {
            t.tsu_sto().write(config.stop_signal_setup_cycles as u32);
            t.t_buf().write(config.stop_signal_hold_cycles as u32);
        });

        self.regs.fifo_ctrl.all_fields().write(self.regs.fifo_ctrl.all_fields().max()).commit();
        self.enable_target(false);
        self.enable_host(true);
        I2c::<HostState> {
            regs: self.regs,
            event_queue: heapless::spsc::Queue::new(),
            target_is_read: false,
            _phantom: core::marker::PhantomData,
        }
    }

    #[inline]
    pub fn into_target(mut self, addr: u8, mask: u8) -> I2c<TargetState> {
        self.regs.target_id.write(|id| {
            id.address0().write((addr as u32) << 1);
            id.mask0().write(mask as u32);
        });
        self.regs.fifo_ctrl.all_fields().write(self.regs.fifo_ctrl.all_fields().max()).commit();

        self.enable_host(false);
        self.enable_target(true);
        I2c::<TargetState> {
            regs: self.regs,
            event_queue: heapless::spsc::Queue::new(),
            target_is_read: false,
            _phantom: core::marker::PhantomData,
        }
    }

    #[inline]
    fn enable_host(&mut self, enable: bool) -> &mut Self {
        self.regs.ctrl.fetch().enablehost().assign(enable).commit();
        self
    }

    #[inline]
    fn enable_target(&mut self, enable: bool) -> &mut Self {
        self.regs
            .ctrl
            .fetch()
            .enabletarget()
            .assign(enable)
            .commit();
        self
    }

    #[inline]
    fn is_host_idle(&mut self) -> bool {
        self.regs.status.fetch().hostidle().is_set()
    }

    #[inline]
    fn wait_host_idle(&mut self) {
        while !self.is_host_idle() {}
    }

    #[inline]
    fn is_target_idle(&mut self) -> bool {
        self.regs.status.fetch().targetidle().is_set()
    }

    #[inline]
    fn wait_target_idle(&mut self) {
        while !self.is_target_idle() {}
    }

    #[inline]
    fn wait_rx_fifo(&mut self) {
        while self.regs.status.fetch().rxempty().is_set() {}
    }

    #[inline]
    fn wait_tx_fifo(&mut self) {
        while self.regs.status.fetch().txfull().is_set() {}
    }

    #[inline]
    fn wait_fmt_fifo(&mut self) {
        while self.regs.status.fetch().fmtfull().is_set() {}
    }

    #[inline]
    fn wait_finished(&mut self) -> bool {
        while !self.regs.status.fetch().fmtempty().is_set() {}
        return true;
    }

    #[inline]
    fn issue_stop(&mut self) {
        self.wait_fmt_fifo();
        self.regs.fdata.stop().set();
        self.regs.fdata.commit();
    }

    #[inline]
    fn read_fifo(&mut self, data: &mut [u8]) {
        for byte in data.iter_mut() {
            self.wait_rx_fifo();
            *byte = self.regs.rdata.fetch().rdata().get() as u8;
        }
    }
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
