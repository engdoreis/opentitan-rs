// Copyright (c) Douglas Reis.
// Licensed under the Apache License, Version 2.0, see LICENSE for details.
// SPDX-License-Identifier: Apache-2.0

use embedtrait::{Event, Target};

use crate::HalError;
use crate::i2c::{I2c, I2cHost, enable_host, enable_target, reset_fifos};

/// I2C block configured as a bus target (device).
///
/// The only way to obtain one is [`I2c::into_target`] (or the `into_target` methods on
/// [`I2cHost`]/[`I2cTarget`], which go through it): the fields are private to this file and
/// `I2c::into_target` is the only place that builds the struct.
pub struct I2cTarget {
    regs: zermio::i2c::I2c,
    event_queue: heapless::spsc::Queue<Event, 4>,
    target_is_read: bool,
}

impl I2c {
    /// Enable target mode answering to the 7-bit `addr` under `mask`, keeping the timing
    /// programmed by [`I2c::new`].
    pub fn into_target(self, addr: u8, mask: u8) -> I2cTarget {
        let mut regs = self.regs;
        regs.target_id.write(|id| {
            id.address0().write((addr as u32) << 1);
            id.mask0().write(mask as u32);
        });
        reset_fifos(&mut regs);
        enable_host(&mut regs, false);
        enable_target(&mut regs, true);
        I2cTarget {
            regs,
            event_queue: heapless::spsc::Queue::new(),
            target_is_read: false,
        }
    }
}

impl I2cTarget {
    /// Switch the block to host mode, keeping the configured timing.
    #[inline]
    pub fn into_host(self) -> I2cHost {
        I2c { regs: self.regs }.into_host()
    }

    /// Reconfigure the target address and mask.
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
        self.regs.status.fetch().targetidle().is_set()
    }

    #[inline]
    pub fn wait_idle(&mut self) {
        while !self.is_idle() {}
    }
}

impl Target for I2cTarget {
    type Error = HalError;

    fn write(&mut self, data: &[u8]) -> Result<(), Self::Error> {
        for byte in data.iter() {
            if self.regs.status.fetch().txfull().is_set() {
                return Err(HalError::BadSize);
            }
            self.regs.txdata.txdata().write(*byte as u32).commit();
        }
        Ok(())
    }

    fn flush(&mut self, tx: bool, rx: bool) {
        self.regs.fifo_ctrl.write(|fifo_ctrl| {
            if tx {
                fifo_ctrl.txrst().set();
            }
            if rx {
                fifo_ctrl.rxrst().set();
            }
        });
    }
}

impl core::iter::Iterator for I2cTarget {
    type Item = Event;
    fn next(&mut self) -> Option<Self::Item> {
        let evt = self.event_queue.dequeue();
        if evt.is_some() {
            return evt;
        }

        if self.regs.fifo_status.fetch().acqlvl().get() < 1 {
            return None;
        }

        Some(match self.regs.acqdata.fetch().signal().get().into() {
            AcqSignal::Start => {
                let addr = self.regs.acqdata.abyte().get() as u8;
                self.target_is_read = (addr & 0x01) == 0x01;
                self.event_queue.enqueue(Event::Addr(addr >> 1)).unwrap();
                if self.target_is_read {
                    self.event_queue.enqueue(Event::Read).unwrap();
                }
                Event::Start
            }
            AcqSignal::Stop => {
                self.regs
                    .fifo_ctrl
                    .all_fields()
                    .write(self.regs.fifo_ctrl.all_fields().max())
                    .commit();
                Event::Stop
            }
            AcqSignal::Repeat => Event::Restart,
            AcqSignal::None => {
                if self.target_is_read {
                    Event::Read
                } else {
                    Event::Write(self.regs.acqdata.abyte().get() as u8)
                }
            }
        })
    }
}

#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AcqSignal {
    None,
    Start = 0x1,
    Stop = 0x2,
    Repeat = 0x3,
}

impl From<u32> for AcqSignal {
    fn from(value: u32) -> Self {
        match value {
            0x1 => AcqSignal::Start,
            0x2 => AcqSignal::Stop,
            0x3 => AcqSignal::Repeat,
            _ => AcqSignal::None,
        }
    }
}
