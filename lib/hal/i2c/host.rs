// Copyright (c) Douglas Reis.
// Licensed under the Apache License, Version 2.0, see LICENSE for details.
// SPDX-License-Identifier: Apache-2.0

use embedtrait::{Action, Host};

use crate::HalError;
use crate::i2c::{Error, HostState};

pub type I2cHost = crate::i2c::I2c<HostState>;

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
