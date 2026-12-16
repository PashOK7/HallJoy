use crate::ui_scene::{Rect, scale};

const NO_ROW: i32 = -1;
const SHOW_TOGGLE: u32 = 1;
const SHOW_THRESHOLD: u32 = 2;
const FIRST_BUTTON: u32 = crate::SIDE_COUNT as u32;
const MAX_ACTIONS: usize = 4 * crate::ACTION_COUNT;

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Action {
    pub pad: u32,
    pub action: u32,
}

#[repr(C)]
#[derive(PartialEq, Eq, Debug)]
pub struct Selection {
    pub row: i32,
    pub flags: u32,
}

impl Selection {
    pub fn show_toggle(&self) -> bool {
        self.flags & SHOW_TOGGLE != 0
    }

    pub fn show_threshold(&self) -> bool {
        self.flags & SHOW_THRESHOLD != 0
    }

    pub fn active(&self, actions: &[Action]) -> Option<Action> {
        actions.get(self.row as usize).copied()
    }
}

pub fn resolve(
    override_enabled: bool,
    separate_saved: bool,
    actions: &[Action],
    preferred: Action,
) -> Selection {
    let row = if override_enabled && separate_saved && !actions.is_empty() {
        actions
            .iter()
            .position(|action| *action == preferred)
            .unwrap_or(0) as i32
    } else {
        NO_ROW
    };
    let show_toggle = override_enabled && (separate_saved || actions.len() > 1);
    let show_threshold = row < 0 || actions[row as usize].action >= FIRST_BUTTON;
    Selection {
        row,
        flags: u32::from(show_toggle) * SHOW_TOGGLE | u32::from(show_threshold) * SHOW_THRESHOLD,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_config_curve_selection(
    override_enabled: u32,
    separate_saved: u32,
    actions: *const Action,
    count: u32,
    preferred: Action,
) -> Selection {
    // The Win32 adapter passes a contiguous array of at most four pads.
    let actions = if count == 0 || count as usize > MAX_ACTIONS || actions.is_null() {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(actions, count as usize) }
    };
    resolve(
        override_enabled != 0,
        separate_saved != 0,
        actions,
        preferred,
    )
}

#[repr(C)]
#[derive(PartialEq, Eq, Debug)]
pub struct GraphSize {
    pub width: i32,
    pub extra_height: i32,
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_config_curve_graph_size(
    dpi: u32,
    client_width: i32,
    sidebar_count: u32,
) -> GraphSize {
    let scaled = |px| scale(dpi, px);
    if sidebar_count == 0 {
        return GraphSize {
            width: scaled(520),
            extra_height: 0,
        };
    }
    GraphSize {
        width: client_width
            .saturating_sub(scaled(96))
            .clamp(scaled(200), scaled(520)),
        extra_height: ((sidebar_count.min(MAX_ACTIONS as u32) as i32) * scaled(36) - scaled(160))
            .max(0),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_config_curve_row_rect(
    dpi: u32,
    graph_right: i32,
    graph_top: i32,
    row: u32,
) -> Rect {
    let scaled = |px| scale(dpi, px);
    let y = graph_top + row.min(MAX_ACTIONS as u32) as i32 * scaled(36);
    Rect::new(
        graph_right + scaled(8),
        y,
        graph_right + scaled(72),
        y + scaled(32),
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_config_curve_row_at(
    dpi: u32,
    graph_right: i32,
    graph_top: i32,
    count: u32,
    x: i32,
    y: i32,
) -> i32 {
    let offset = y.saturating_sub(graph_top);
    if offset < 0 {
        return NO_ROW;
    }
    let row = (offset / scale(dpi, 36)) as u32;
    if row < count.min(MAX_ACTIONS as u32)
        && halljoy_config_curve_row_rect(dpi, graph_right, graph_top, row).contains(x, y)
    {
        row as i32
    } else {
        NO_ROW
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AXIS: Action = Action { pad: 0, action: 0 };
    const TRIGGER: Action = Action {
        pad: 0,
        action: FIRST_BUTTON - 1,
    };
    const BUTTON: Action = Action {
        pad: 0,
        action: FIRST_BUTTON,
    };
    const OTHER_PAD: Action = Action {
        pad: 1,
        action: FIRST_BUTTON,
    };

    #[test]
    fn separate_mode_keeps_preference_by_pad_and_action() {
        assert_eq!(
            resolve(true, true, &[OTHER_PAD, AXIS, BUTTON], BUTTON).row,
            2
        );
        assert_eq!(
            resolve(true, true, &[AXIS, BUTTON, OTHER_PAD], OTHER_PAD).row,
            2
        );
        assert_eq!(resolve(true, true, &[AXIS, OTHER_PAD], BUTTON).row, 0);
    }

    #[test]
    fn separate_toggle_retains_saved_mode_with_no_bindings() {
        assert_eq!(
            resolve(false, true, &[AXIS, BUTTON], AXIS),
            Selection {
                row: -1,
                flags: SHOW_THRESHOLD
            }
        );
        assert_eq!(
            resolve(true, true, &[], AXIS),
            Selection {
                row: -1,
                flags: SHOW_TOGGLE | SHOW_THRESHOLD
            }
        );
        assert_eq!(
            resolve(true, false, &[AXIS], AXIS),
            Selection {
                row: -1,
                flags: SHOW_THRESHOLD
            }
        );
        assert_eq!(
            resolve(true, false, &[AXIS, BUTTON], AXIS),
            Selection {
                row: -1,
                flags: SHOW_TOGGLE | SHOW_THRESHOLD
            }
        );
    }

    #[test]
    fn separate_only_shows_threshold_for_digital_actions() {
        assert_eq!(
            resolve(true, true, &[AXIS, BUTTON], AXIS).flags,
            SHOW_TOGGLE
        );
        assert_eq!(
            resolve(true, true, &[AXIS, TRIGGER], TRIGGER).flags,
            SHOW_TOGGLE
        );
        assert_eq!(
            resolve(true, true, &[AXIS, BUTTON], BUTTON).flags,
            SHOW_TOGGLE | SHOW_THRESHOLD
        );
    }

    #[test]
    fn row_layout_shares_paint_and_hit_geometry() {
        for dpi in [96, 120, 144, 192] {
            let scaled = |px| scale(dpi, px);
            assert_eq!(
                halljoy_config_curve_graph_size(dpi, scaled(400), 0),
                GraphSize {
                    width: scaled(520),
                    extra_height: 0
                }
            );
            assert_eq!(
                halljoy_config_curve_graph_size(dpi, scaled(120), 4).width,
                scaled(200)
            );
            assert_eq!(
                halljoy_config_curve_graph_size(dpi, scaled(800), 4).extra_height,
                0
            );
            let graph = halljoy_config_curve_graph_size(dpi, scaled(400), 5);
            assert_eq!(graph.width, scaled(400) - scaled(96));
            assert_eq!(graph.extra_height, 5 * scaled(36) - scaled(160));

            let top = scaled(80);
            let right = scaled(400);
            let row = halljoy_config_curve_row_rect(dpi, right, top, 4);
            let hit = |x, y| halljoy_config_curve_row_at(dpi, right, top, 5, x, y);
            assert_eq!(hit(row.left, row.top), 4);
            assert_eq!(hit(row.right - 1, row.bottom - 1), 4);
            assert_eq!(hit(row.left, row.top - 1), -1);
            assert_eq!(hit(row.left, row.bottom), -1);
            assert_eq!(hit(row.right, row.top), -1);
            assert_eq!(hit(row.left, top + 5 * scaled(36)), -1);
        }
    }
}
