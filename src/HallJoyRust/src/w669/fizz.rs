//! Fizz Magnetic W669 layouts. The factory HID table is indexed by sensor,
//! independently of the user's digital assignments. See REDRAGON_K617_HE_2026-12-22.md.
use super::{MAP_6, MAP_7, Matrix};

pub const ANSI: &str = "Redragon K617 HE ANSI";
pub const ISO: &str = "Redragon K617 HE ISO";
pub const ABNT2: &str = "Redragon K617 HE ABNT2";
const US: &str = "7153USHEXYXCPARGB";
const UK: &str = "7153UKHEXYXCPARGB";
const BR: &str = "7153BRHEXYXCPARGB";

// The ISO PCB matches ABNT2 except for the International1 key.
// Right Shift stays at 102 and right Ctrl at 124 on both boards.
static ISO_MATRIX: Matrix = {
    let mut m = MAP_7;
    m[100] = 0;
    m
};

// Only exact products with a verified matrix. The DC546 and older JC files
// have the same 61 positions. Their retail names are not established.
pub fn preset(product: &str) -> Option<&'static str> {
    match product {
        US | "7153USHEXYXACPARGB" | "7153USHEXYXX6GTCPARGB"
        | "7153USHEDC546CPARGB" | "7153USHEXYXJCARGB" => Some(ANSI),
        UK => Some(ISO),
        BR => Some(ABNT2),
        _ => None,
    }
}

pub(super) fn matrix(product: &str) -> Option<&'static Matrix> {
    match preset(product)? {
        ANSI => Some(&MAP_6),
        ISO => Some(&ISO_MATRIX),
        ABNT2 => Some(&MAP_7),
        _ => None,
    }
}

// These are exact USB descriptor fallbacks only when 0D supplied no product.
// "Gaming Keyboard" and the bare K617 name occur on other hardware.
pub(super) fn descriptor(upper: &str) -> Option<&'static str> {
    match upper {
        "K617RGB-M" | "K617RGB-MP" => Some(US),
        "K617RGB-MPSP" => Some(UK),
        "K617RGB-MP (PT)" | "K617RGB-MP-PT" => Some(BR),
        _ => None,
    }
}
