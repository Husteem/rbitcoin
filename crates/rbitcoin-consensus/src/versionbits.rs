//! BIP9 version bits (Core `versionbits.cpp`).

/// Core `VERSIONBITS_TOP_BITS`: the version prefix of a block that signals.
pub const VERSIONBITS_TOP_BITS: i32 = 0x2000_0000;
/// Core `VERSIONBITS_TOP_MASK`.
pub const VERSIONBITS_TOP_MASK: i32 = 0xE000_0000_u32 as i32;

/// Core `VersionBitsConditionChecker::Condition`: `version` carries the BIP9
/// top bits and sets `bit`.
#[must_use]
pub const fn signals(version: i32, bit: u8) -> bool {
    version & VERSIONBITS_TOP_MASK == VERSIONBITS_TOP_BITS && (version >> bit) & 1 == 1
}
