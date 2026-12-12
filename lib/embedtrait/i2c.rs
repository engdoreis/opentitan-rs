// Copyright (c) Douglas Reis.
// Licensed under the Apache License, Version 2.0, see LICENSE for details.
// SPDX-License-Identifier: Apache-2.0

#[derive(Debug, PartialEq)]
pub enum Action<'r, 'w> {
    Start,
    Addr(u16),
    Read(&'r mut [u8]),
    Write(&'w [u8]),
    Stop,
}

pub trait Host {
    type Error;
    fn transfer(&mut self, trans: &mut [Action]) -> Result<(), Self::Error>;
}

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Start,
    Addr(u8),
    Read,
    Write(u8),
    Stop,
    Nack,
    Restart,
}

pub trait Target: core::iter::Iterator<Item = Event> {
    type Error;

    fn write(&mut self, data: &[u8]) -> Result<(), Self::Error>;

    fn flush(&mut self, tx: bool, rx: bool);
}
