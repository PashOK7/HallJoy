//! Generic gamepad controls for uinput and HID. Positive screen Y is down.
use crate::Frame;

pub fn button(frame: &Frame, bit: usize) -> i32 {
    ((frame.buttons >> bit) & 1) as i32
}

// Keep an exact zero at rest and reach both asymmetric signed endpoints.
pub fn invert_y(input: i16) -> i32 {
    match input {
        i16::MIN => i32::from(i16::MAX),
        i16::MAX => i32::from(i16::MIN),
        _ => -i32::from(input),
    }
}

pub fn axes(frame: &Frame) -> [i32; 8] {
    let [lx, ly, rx, ry] = frame.axes;
    let [lt, rt] = frame.triggers;
    [
        i32::from(lx),
        invert_y(ly),
        i32::from(rx),
        invert_y(ry),
        i32::from(lt),
        i32::from(rt),
        button(frame, 14) - button(frame, 13),
        button(frame, 12) - button(frame, 11),
    ]
}

/// No report ID. Two button bytes (11 buttons, one pad bit, hat),
/// four little-endian stick coordinates and two unsigned triggers.
pub const REPORT_LEN: usize = 12;
pub const DESCRIPTOR: &[u8] = &[
    0x05, 0x01, 0x09, 0x05, 0xa1, 0x01, // Generic Desktop / Game Pad
    0x05, 0x09, 0x19, 0x01, 0x29, 0x0b, // Button 1..11
    0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x0b, 0x81, 0x02, 0x95, 0x01, 0x81,
    0x03, // one bit of padding
    0x05, 0x01, 0x09, 0x39, 0x25, 0x07, // eight-way hat plus null
    0x35, 0x00, 0x46, 0x3b, 0x01, 0x65, 0x14, 0x75, 0x04, 0x81, 0x42, 0x65, 0x00, 0x45,
    0x00, // reset units and physical bounds
    0x09, 0x30, 0x09, 0x31, 0x09, 0x33, 0x09, 0x34, // X, Y, Rx, Ry
    0x16, 0x00, 0x80, 0x26, 0xff, 0x7f, 0x75, 0x10, 0x95, 0x04, 0x81, 0x02, 0x09, 0x32, 0x09,
    0x35, // Z, Rz
    0x15, 0x00, 0x26, 0xff, 0x00, 0x75, 0x08, 0x95, 0x02, 0x81, 0x02, 0xc0,
];

pub fn report(frame: &Frame) -> [u8; REPORT_LEN] {
    let a = axes(frame);
    // Clockwise from north. Null is outside the logical range.
    let hat = match (a[6], a[7]) {
        (0, -1) => 0,
        (1, -1) => 1,
        (1, 0) => 2,
        (1, 1) => 3,
        (0, 1) => 4,
        (-1, 1) => 5,
        (-1, 0) => 6,
        (-1, -1) => 7,
        _ => 8,
    };
    let mut result = [0; REPORT_LEN];
    let bits = (frame.buttons as u16 & 0x07ff) | (hat << 12);
    result[..2].copy_from_slice(&bits.to_le_bytes());
    for (out, value) in result[2..10].chunks_exact_mut(2).zip(a) {
        out.copy_from_slice(&(value as i16).to_le_bytes());
    }
    result[10..].copy_from_slice(&frame.triggers);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_preserves_precision_and_releases_all_controls() {
        let mut frame = Frame::default();
        assert_eq!(report(&frame), [0, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        frame.axes = [1, -1, i16::MIN, i16::MAX];
        frame.triggers = [1, 255];
        frame.buttons = u64::MAX;
        assert_eq!(
            report(&frame),
            [0xff, 0x87, 1, 0, 1, 0, 0, 0x80, 0, 0x80, 1, 255]
        );
        for bit in 0..11 {
            let frame = Frame {
                buttons: 1 << bit,
                ..Default::default()
            };
            assert_eq!(
                u16::from_le_bytes(report(&frame)[..2].try_into().unwrap()),
                0x8000 | (1 << bit)
            );
        }
    }

    #[test]
    fn diagonals_and_opposite_directions_have_a_single_hat_value() {
        for (dir, hat) in [
            (1, 0),
            (9, 1),
            (8, 2),
            (10, 3),
            (2, 4),
            (6, 5),
            (4, 6),
            (5, 7),
            (0, 8),
            (3, 8),
            (12, 8),
            (15, 8),
            (7, 6),
            (11, 2),
            (13, 0),
            (14, 4),
        ] {
            let frame = Frame {
                buttons: dir << 11,
                ..Default::default()
            };
            assert_eq!(report(&frame)[1], hat << 4, "{dir}");
        }
    }
}
