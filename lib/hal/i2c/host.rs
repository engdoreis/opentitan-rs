// Copyright (c) Douglas Reis.
// Licensed under the Apache License, Version 2.0, see LICENSE for details.
// SPDX-License-Identifier: Apache-2.0

use embedtrait::{Action, Host};

use crate::HalError;
use crate::i2c::{Error, I2c, I2cTarget, enable_host, enable_target, reset_fifos};

/// I2C block configured as a bus host (controller).
///
/// The only way to obtain one is [`I2c::into_host`] (or [`I2cTarget::into_host`], which goes
/// through it): the fields are private to this file and `I2c::into_host` is the only place that
/// builds the struct.
pub struct I2cHost {
    regs: zermio::i2c::I2c,
}

impl I2c {
    /// Enable host mode, keeping the timing programmed by [`I2c::new`].
    pub fn into_host(self) -> I2cHost {
        let mut regs = self.regs;
        reset_fifos(&mut regs);
        enable_target(&mut regs, false);
        enable_host(&mut regs, true);
        I2cHost { regs }
    }
}

impl I2cHost {
    /// Switch the block to target mode, keeping the configured timing.
    #[inline]
    pub fn into_target(self, addr: u8, mask: u8) -> I2cTarget {
        I2c { regs: self.regs }.into_target(addr, mask)
    }

    /// Give back the underlying registers.
    #[inline]
    pub fn release(self) -> zermio::i2c::I2c {
        self.regs
    }

    #[inline]
    pub fn is_idle(&mut self) -> bool {
        self.regs.status.fetch().hostidle().is_set()
    }

    #[inline]
    pub fn wait_idle(&mut self) {
        while !self.is_idle() {}
    }

    #[inline]
    fn wait_rx_fifo(&mut self) {
        while self.regs.status.fetch().rxempty().is_set() {}
    }

    #[inline]
    fn wait_fmt_fifo(&mut self) {
        while self.regs.status.fetch().fmtfull().is_set() {}
    }

    #[inline]
    fn wait_finished(&mut self) -> bool {
        while !self.regs.status.fetch().fmtempty().is_set() {}
        true
    }

    #[inline]
    fn read_fifo(&mut self, data: &mut [u8]) {
        for byte in data.iter_mut() {
            self.wait_rx_fifo();
            *byte = self.regs.rdata.fetch().rdata().get() as u8;
        }
    }
}

impl Host for I2cHost {
    type Error = HalError;

    fn transfer(&mut self, trans: &mut [Action]) -> Result<(), Self::Error> {
        let mut transmiting = false;
        self.regs.fdata.all_fields().clear();
        self.regs.intr_state.nak().set().commit();
        let mut iter = trans.iter_mut().peekable();
        while let Some(item) = iter.next() {
            match item {
                Action::Start => {
                    self.wait_finished();
                    self.regs.fdata.start().set();
                }
                Action::Addr(addr) => {
                    self.regs.fdata.fbyte().write((*addr << 1) as u32);
                }
                Action::Write(data) => {
                    if !transmiting {
                        self.wait_fmt_fifo();
                        self.regs.fifo_ctrl.fetch().rxrst().set().commit();
                        // Emit the start + addr + W
                        self.regs.fdata.commit();
                        self.regs.fdata.all_fields().clear();
                        if !self.wait_finished() || self.regs.intr_state.fetch().nak().is_set() {
                            self.regs.intr_state.nak().set().commit();
                            return Err(Error::Nack.into());
                        }
                    }
                    let next = iter.peek();
                    if let Some((last_byte, prefix)) = data.split_last() {
                        for byte in prefix {
                            self.regs.fdata.fbyte().write(*byte as u32).commit();
                        }
                        self.regs.fdata.write(|fdata| {
                            fdata.fbyte().write(*last_byte as u32);
                            let is_next_stop = matches!(next, Some(Action::Stop));
                            fdata.stop().assign(is_next_stop);
                        });
                    }

                    let is_last = !matches!(next, Some(Action::Write(_)));
                    transmiting = !is_last;
                }
                Action::Read(buffer) => {
                    if matches!(iter.peek(), Some(Action::Read(_))) {
                        // Contiguious reads are not supported on this controller.
                        return Err(HalError::NotSupported);
                    }
                    self.wait_fmt_fifo();
                    // Emit the start + addr + R
                    self.regs.fdata.write(|fdata| {
                        fdata.fbyte().write_mask(0x01_u32);
                    });
                    if !self.wait_finished() || self.regs.intr_state.fetch().nak().is_set() {
                        self.regs.intr_state.nak().set().commit();
                        return Err(Error::Nack.into());
                    }

                    // Request the controller to read buffer.len() bytes.
                    self.regs.fdata.write(|fdata| {
                        fdata.readb().set();
                        fdata.stop().set();
                        fdata.fbyte().write(buffer.len() as u32);
                    });

                    self.read_fifo(buffer);
                }
                Action::Stop => {
                    // The stop must be handled with the last write or read on this controller.
                }
            }
        }
        if self.regs.intr_state.fetch().nak().is_set() {
            return Err(Error::Nack.into());
        }

        Ok(())
    }
}
