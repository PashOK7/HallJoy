//! RongYuan receiver travel pages are requested asynchronously. Only interrupt
//! changes after the actual send supersede the corresponding table positions.
use super::{Report, halljoy_ry_travel};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

#[repr(transparent)]
pub struct Order([AtomicU32; 128]);

impl Default for Order {
    fn default() -> Self {
        Self([const { AtomicU32::new(0) }; 128])
    }
}
impl Order {
    pub fn event(&self, slot: usize) {
        if let Some(seq) = self.0.get(slot) {
            seq.fetch_add(1, Relaxed);
        }
    }

    pub fn before(&self, page: usize) -> [u32; 32] {
        if page >= 4 {
            return [0; 32];
        }
        std::array::from_fn(|i| self.0[page * 32 + i].load(Relaxed))
    }

    // The host serializes acceptance and publication against stream updates.
    pub fn accepted(&self, page: usize, ticket: &[u32; 32]) -> u32 {
        if page >= 4 {
            return 0;
        }
        let mut mask = 0;
        for (i, &seq) in ticket.iter().enumerate() {
            if self.0[page * 32 + i].load(Relaxed) == seq {
                mask |= 1 << i;
            }
        }
        mask
    }
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_ry_rf_event_v1(order: &Order, slot: u32) {
    order.event(slot as usize);
}
#[unsafe(no_mangle)]
extern "C" fn halljoy_ry_rf_before_v1(order: &Order, page: u32, out: &mut [u32; 32]) {
    *out = order.before(page as usize);
}
#[unsafe(no_mangle)]
extern "C" fn halljoy_ry_rf_mask_v1(order: &Order, page: u32, ticket: &[u32; 32]) -> u32 {
    order.accepted(page as usize, ticket)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ry_rf_page_v1(
    reply: &Report,
    page: u32,
    units: u32,
    out: &mut [u16; 32],
) -> u32 {
    if units == 0 || page >= 4 {
        return 4;
    }
    if reply[0] != 0 {
        return 1;
    }
    if reply[1..5] == [0xe5, 0xfe, 1, page as u8] {
        return 2;
    }
    if !halljoy_ry_travel(reply, units, out) {
        return 3;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn receiver_tickets_belong_to_one_page_and_one_request() {
        let order = Order::default();
        for page in 0..4 {
            let ticket = order.before(page);
            order.event(page * 32);
            order.event(page * 32 + 31);
            assert_eq!(order.accepted(page, &ticket), 0x7fff_fffe);
            assert_eq!(order.accepted(page, &order.before(page)), u32::MAX);
        }
        assert_eq!(order.accepted(4, &[0; 32]), 0);
        let mut out = [91; 32];
        let mut packet = [0; 65];
        packet[1..5].copy_from_slice(&[0xe5, 0xfe, 1, 3]);
        assert_eq!(halljoy_ry_rf_page_v1(&packet, 3, 20000, &mut out), 2);
        assert_eq!(out, [91; 32]);
        assert_eq!(halljoy_ry_rf_page_v1(&[0; 65], 3, 400, &mut out), 0);
        assert_eq!(out, [0; 32]);
    }
}
