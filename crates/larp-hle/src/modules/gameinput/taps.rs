//! Keep a sampled digital tap visible to one current-reading request
//! for this pad. With an 8 ms poll, a short press and release can both
//! precede the next title frame. Never replay taps on a later device or
//! after a long stall; analog stick motion follows its own rules.
use super::PadState;

#[derive(Default)]
pub(super) struct Taps {
    previous: u16,
    pending: u16,
    expires: [u64; 16],
}

fn bits(p: PadState) -> u16 {
    (p.buttons & 0x3fff) as u16 | (u16::from(p.left_trigger > 0.5) << 14) | (u16::from(p.right_trigger > 0.5) << 15)
}

impl Taps {
    pub(super) fn actions(&mut self, pad: PadState, active: bool, now: u64) -> PadState {
        let buttons = pad.buttons & (super::UP | super::MENU | super::VIEW | super::Y);
        if active && buttons & super::MENU != 0 && u32::from(self.previous) & super::MENU == 0 {
            crate::mapmouse::menu_pressed();
        }
        self.poll(PadState { buttons, ..Default::default() }, active, now)
    }

    pub(super) fn poll(&mut self, mut keys: PadState, active: bool, now: u64) -> PadState {
        if !active {
            self.previous = 0;
            self.pending = 0;
            return keys;
        }
        let down = bits(keys);
        let rising = down & !std::mem::replace(&mut self.previous, down);
        self.pending |= rising;
        let mut check = self.pending;
        while check != 0 {
            let i = check.trailing_zeros() as usize;
            let bit = 1u16 << i;
            check &= !bit;
            if rising & bit != 0 {
                self.expires[i] = now.saturating_add(100_000);
            } else if now >= self.expires[i] {
                self.pending &= !bit;
            }
        }
        keys.buttons |= u32::from(self.pending & 0x3fff);
        if self.pending & (1 << 14) != 0 { keys.left_trigger = 1.0; }
        if self.pending & (1 << 15) != 0 { keys.right_trigger = 1.0; }
        keys
    }

    pub(super) fn read(&mut self, pad: PadState) { self.pending &= !bits(pad); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::gameinput::A;

    #[test]
    fn xbox_actions_bridge_one_slow_frame_but_not_a_stall_or_disconnect() {
        use crate::modules::gameinput::{MENU, UP, VIEW, Y};
        let mut taps = Taps::default();
        let rest = PadState::default();
        for button in [UP, MENU, VIEW, Y] {
            let pad = PadState { buttons: button | A, right_trigger: 0.75, left_x: 0.5, ..rest };
            taps.actions(pad, true, 1);
            let held = taps.actions(rest, true, 60_000);
            assert_eq!(held, PadState { buttons: button, ..rest });
            taps.read(held);
            assert_eq!(taps.actions(rest, true, 64_000), rest);
            taps.actions(pad, true, 70_000);
            assert_eq!(taps.actions(rest, true, 180_000), rest);
            taps.actions(pad, true, 190_000);
            assert_eq!(taps.actions(rest, false, 200_000), rest);
            assert_eq!(taps.actions(rest, true, 210_000), rest);
        }
    }

    #[test]
    fn a_16ms_press_reaches_a_30fps_reader_once_on_its_own_device() {
        let neutral = PadState::default();
        let held = PadState { buttons: A, right_trigger: 1., ..neutral };
        let mut slots: [Taps; 2] = Default::default();
        for slot in &mut slots {
            slot.poll(held, true, 8_000);
            assert_eq!(slot.poll(neutral, true, 24_000), held);
        }
        slots[1].read(held);
        assert_eq!(slots[1].poll(neutral, true, 32_000), neutral);
        let read = slots[0].poll(neutral, true, 32_000);
        assert_eq!(read, held);
        slots[0].read(read);
        assert_eq!(slots[0].poll(neutral, true, 40_000), neutral);
    }

    #[test]
    fn unread_edges_expire_independently_and_capture_changes_discard_them() {
        let mut t = Taps::default();
        let rest = PadState::default();
        t.poll(PadState { left_trigger: 1., right_x: 0.8, ..rest }, true, 5);
        let second = PadState { buttons: A, ..rest };
        t.poll(second, true, 80_005);
        assert_eq!(t.poll(rest, true, 100_005), second);
        assert_eq!(t.poll(rest, false, 105_005), rest);
        assert_eq!(t.poll(rest, true, 115_005), rest);
    }
}
