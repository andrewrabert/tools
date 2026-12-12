//! 3DS AES key material and the hardware key scrambler.
use std::fmt;

const SCRAMBLER: u128 = 0x1FF9_E9AA_C5FE_0408_0245_91DC_5D52_768A;

#[derive(Clone, Copy)]
pub enum KeySet {
    Retail,
    Dev,
}

impl KeySet {
    pub fn from_dev(dev: bool) -> Self {
        if dev { KeySet::Dev } else { KeySet::Retail }
    }

    fn keyx(self, slot: Keyslot) -> u128 {
        match (self, slot) {
            (KeySet::Retail, Keyslot::Slot18) => 0x82E9_C9BE_BFB8_BDB8_75EC_C0A0_7D47_4374,
            (KeySet::Retail, Keyslot::Slot1B) => 0x45AD_0495_3992_C7C8_9372_4A9A_7BCE_6182,
            (KeySet::Retail, Keyslot::Slot25) => 0xCEE7_D8AB_30C0_0DAE_850E_F5E3_82AC_5AF3,
            (KeySet::Retail, Keyslot::Slot2C) => 0xB98E_95CE_CA3E_4D17_1F76_A94D_E934_C053,
            (KeySet::Dev, Keyslot::Slot18) => 0x304B_F146_8372_EE64_115E_BD40_93D8_4276,
            (KeySet::Dev, Keyslot::Slot1B) => 0x6C8B_2944_A072_6035_F941_DFC0_1852_4FB6,
            (KeySet::Dev, Keyslot::Slot25) => 0x8190_7A4B_6F1B_4732_3A67_7974_CE4A_D71B,
            (KeySet::Dev, Keyslot::Slot2C) => 0x5102_0751_5507_CBB1_8E24_3DCB_85E2_3A1D,
        }
    }

    pub fn normal_key(self, slot: Keyslot, keyy: KeyY) -> NormalKey {
        let scramble_key = self.keyx(slot);
        NormalKey(
            (scramble_key.rotate_left(2) ^ keyy.0)
                .wrapping_add(SCRAMBLER)
                .rotate_left(87),
        )
    }
}

#[derive(Clone, Copy)]
pub enum Keyslot {
    Slot18,
    Slot1B,
    Slot25,
    Slot2C,
}

impl fmt::Display for Keyslot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let id: u8 = match self {
            Keyslot::Slot18 => 0x18,
            Keyslot::Slot1B => 0x1B,
            Keyslot::Slot25 => 0x25,
            Keyslot::Slot2C => 0x2C,
        };
        write!(f, "0x{id:02X}")
    }
}

#[derive(Clone, Copy)]
pub struct KeyY(u128);

impl From<[u8; 16]> for KeyY {
    fn from(bytes: [u8; 16]) -> Self {
        KeyY(u128::from_be_bytes(bytes))
    }
}

#[derive(Clone, Copy)]
pub struct NormalKey(u128);

impl NormalKey {
    pub const ZERO: NormalKey = NormalKey(0);

    pub fn to_bytes(self) -> [u8; 16] {
        self.0.to_be_bytes()
    }
}
