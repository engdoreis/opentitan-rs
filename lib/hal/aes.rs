// Copyright (c) Douglas Reis.
// Licensed under the Apache License, Version 2.0, see LICENSE for details.
// SPDX-License-Identifier: Apache-2.0

pub struct Aes {
    regs: zermio::aes::Aes,
}

impl Aes {
    #[inline]
    pub fn new(regs: zermio::aes::Aes, cfg: Config) -> Self {
        let mut aes = Self { regs };

        aes.regs.ctrl_shadowed.write(|ctrl| {
            ctrl.all_fields().write(0);
            ctrl.prng_reseed_rate().write(cfg.reseeding as u32);
            ctrl.manual_operation().assign(cfg.manual_operation);
        });

        //Write second time to shadowed register.
        aes.regs.ctrl_shadowed.commit();

        aes.regs.ctrl_aux_shadowed.write(|ctrl| {
            ctrl.force_masks().assign(cfg.force_masks);
            ctrl.key_touch_forces_reseed()
                .assign(cfg.reseed_on_key_change);
        });

        //Write second time to shadowed register.
        aes.regs.ctrl_aux_shadowed.commit();
        aes
    }

    #[inline]
    fn start(&mut self, op: Operation, mode: Mode, key: &Key) {
        while !self.regs.status.fetch().idle().is_set() {}

        let sideload_key = key.shares().is_none();

        self.regs.ctrl_shadowed.update(|ctrl| {
            ctrl.operation().write(op as u32);
            ctrl.mode().write(mode.bits());
            ctrl.key_len().write(key.size());
            ctrl.sideload().assign(sideload_key);
        });
        self.regs.ctrl_shadowed.commit();

        if let Some((share0, share1)) = key.shares() {
            for (reg, &word) in self.regs.key_share0.iter_mut().zip(share0) {
                reg.key_share0().write(word).commit();
            }
            for (reg, &word) in self.regs.key_share1.iter_mut().zip(share1) {
                reg.key_share1().write(word).commit();
            }
        }

        if let Some(iv) = mode.iv() {
            for (reg, &word) in self.regs.iv.iter_mut().zip(iv) {
                reg.iv().write(word).commit();
            }
        }
    }

    #[inline]
    pub fn start_decrypt(&mut self, mode: Mode, key: &Key) {
        self.start(Operation::Decrypt, mode, key)
    }

    #[inline]
    pub fn start_encrypt(&mut self, mode: Mode, key: &Key) {
        self.start(Operation::Encrypt, mode, key)
    }

    #[inline]
    pub fn stop(&mut self) {
        while !self.regs.status.fetch().idle().is_set() {}
        self.regs.trigger.data_out_clear().set().commit();
        while !self.regs.status.fetch().idle().is_set() {}
    }

    /// Load one 16-byte block, trigger encryption, and wait for the unit to finish.
    pub fn load(&mut self, block: &[u8; 16]) {
        while !self.regs.status.fetch().input_ready().is_set() {}
        for (reg, bytes) in self.regs.data_in.iter_mut().zip(block.chunks(4)) {
            reg.data_in()
                .write(u32::from_le_bytes(bytes.try_into().unwrap()))
                .commit();
        }
        self.regs.trigger.start().set().commit();
        while !self.regs.status.fetch().idle().is_set() {}
    }

    /// Read one 16-byte block of output. Must be called after [`load`].
    pub fn read(&mut self, block: &mut [u8; 16]) {
        while !self.regs.status.fetch().output_valid().is_set() {}
        for (reg, bytes) in self.regs.data_out.iter().zip(block.chunks_mut(4)) {
            for (byte, data_out) in bytes
                .iter_mut()
                .zip(reg.fetch().data_out().get().to_le_bytes())
            {
                *byte = data_out;
            }
        }
    }
}

#[derive(Debug)]
pub struct Config {
    reseeding: MaskReseeding,
    manual_operation: bool,
    reseed_on_key_change: bool,
    force_masks: bool,
    ctrl_aux_lock: bool,
}

impl core::default::Default for Config {
    fn default() -> Self {
        Self {
            reseeding: MaskReseeding::Per8kBlock,
            manual_operation: true,
            reseed_on_key_change: false,
            force_masks: false,
            ctrl_aux_lock: false,
        }
    }
}

#[repr(u32)]
enum Operation {
    Encrypt = 1, // AES_ENC = 2'b01
    Decrypt = 2, // AES_DEC = 2'b10
}

#[derive(Debug)]
#[repr(u32)]
enum MaskReseeding {
    PerBlock = 1 << 0,
    Per64Block = 1 << 1,
    Per8kBlock = 1 << 2,
}

#[derive(Debug)]
pub enum Mode<'a> {
    Ecb,
    Cbc(&'a [u32; 4]),
    Cfb(&'a [u32; 4]),
    Ofb(&'a [u32; 4]),
    Ctr(&'a [u32; 4]),
}

impl<'a> Mode<'a> {
    fn bits(&self) -> u32 {
        match self {
            Mode::Ecb => 1 << 0,
            Mode::Cbc(_) => 1 << 1,
            Mode::Cfb(_) => 1 << 2,
            Mode::Ofb(_) => 1 << 3,
            Mode::Ctr(_) => 1 << 4,
        }
    }

    fn iv(&self) -> Option<&[u32]> {
        match self {
            Mode::Ecb => None,
            Mode::Cbc(iv) | Mode::Cfb(iv) | Mode::Ofb(iv) | Mode::Ctr(iv) => Some(*iv),
        }
    }
}

#[derive(Debug)]
pub enum Key {
    Sideloaded,
    Key128([[u32; 4]; 2]),
    Key192([[u32; 6]; 2]),
    Key256([[u32; 8]; 2]),
}

impl Key {
    fn shares(&self) -> Option<(&[u32], &[u32])> {
        match self {
            Key::Key128(s) => Some((&s[0], &s[1])),
            Key::Key192(s) => Some((&s[0], &s[1])),
            Key::Key256(s) => Some((&s[0], &s[1])),
            Key::Sideloaded => None,
        }
    }

    fn size(&self) -> u32 {
        match self {
            Key::Key128(_) => 0x01 << 0,
            Key::Key192(_) => 0x01 << 1,
            Key::Key256(_) => 0x01 << 2,
            Key::Sideloaded => 0x01 << 2,
        }
    }

    pub fn from_key_128(key: [u32; 4], share: [u32; 4]) -> Self {
        let share1 = core::array::from_fn(|i| key[i] ^ share[i]);
        let shares: [[u32; 4]; 2] = [share, share1];
        Self::Key128(shares)
    }

    pub fn from_key_192(key: [u32; 6], share: [u32; 6]) -> Self {
        let share1 = core::array::from_fn(|i| key[i] ^ share[i]);
        let shares: [[u32; 6]; 2] = [share, share1];
        Self::Key192(shares)
    }

    pub fn from_key_256(key: [u8; 32], share: [u8; 32]) -> Self {
        let to_words = |bytes: [u8; 32]| -> [u32; 8] {
            core::array::from_fn(|i| u32::from_le_bytes(bytes[i * 4..][..4].try_into().unwrap()))
        };
        let key_words = to_words(key);
        let share_words = to_words(share);
        let share1: [u32; 8] = core::array::from_fn(|i| key_words[i] ^ share_words[i]);
        Self::Key256([share_words, share1])
    }
}
