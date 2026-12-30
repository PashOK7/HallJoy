//! Optional choice of the last processor threads for HallJoy.
//!
//! Most programs and games start on the first threads. On processors with two
//! kinds of cores only the fast ones count, because input must not wait.
use super::*;
use super::host::processors as system;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Thread {
    /// As in Task Manager, from 0.
    pub number: u32,
    /// Higher is faster. Equal on processors with one kind of cores.
    pub speed: u32,
    /// How the system names it.
    pub id: u32,
}

const SECTION: &str = "Performance";
const LAST_THREADS: &str = "LastThreads";
const CHOICES: [usize; 3] = [2, 4, 8];

/// The last `count` of the fastest threads, or none if that would leave no others.
fn last(all: &[Thread], count: usize) -> Vec<Thread> {
    let best = all.iter().map(|thread| thread.speed).max().unwrap_or(0);
    let mut fast: Vec<_> = all.iter().copied().filter(|thread| thread.speed == best).collect();
    fast.sort_by_key(|thread| thread.number);
    if count == 0 || fast.len() <= count { Vec::new() } else { fast.split_off(fast.len() - count) }
}

#[derive(Default)]
pub(super) struct Processors {
    all: Vec<Thread>,
    count: usize,
    chosen: Vec<Thread>,
}

impl Processors {
    pub(super) fn read(global: &ProfileDocument, isolated: bool) -> Self {
        let all = system::threads().unwrap_or_default();
        let count = global.get(SECTION, LAST_THREADS).and_then(|text| text.parse().ok())
            .filter(|count| CHOICES.contains(count)).unwrap_or(0);
        let mut state = Self { all, ..Self::default() };
        // A saved choice that this processor cannot offer changes nothing.
        if !isolated && count != 0 { let _ = state.apply(count); }
        state
    }

    fn apply(&mut self, count: usize) -> io::Result<()> {
        let chosen = last(&self.all, count);
        system::apply(&chosen)?;
        self.count = if chosen.is_empty() { 0 } else { count };
        self.chosen = chosen;
        Ok(())
    }
}

impl App {
    pub(super) fn processors_control(&mut self, ui: &mut egui::Ui) {
        // macOS has no such choice, and a small processor has no spare threads.
        let offered: Vec<_> = CHOICES.into_iter().filter(|&count| !last(&self.processors.all, count).is_empty()).collect();
        if offered.is_empty() { return; }
        let name = |count: usize| if count == 0 { tr("Chosen by the system").to_owned() }
            else { tr("Last {0}").replace("{0}", &count.to_string()) };
        let title = widgets::row(ui, 20.);
        widgets::caption(ui, title, tr("Processor threads"));
        ui.add_space(6.);
        let widest = [0].into_iter().chain(offered.iter().copied()).map(|count| widgets::measure(ui, &name(count))).fold(0., f32::max);
        let (_, area) = ui.allocate_space(Vec2::new(ui.available_width().min(180_f32.max(widest + 34.)), 26.));
        let face = combo_face(ui, area, "processor-threads", &name(self.processors.count));
        let mut wanted = None;
        combo_popup(&face, area.width(), |ui, height| {
            for count in [0].into_iter().chain(offered.iter().copied()) {
                if combo_item(ui, height, self.processors.count == count, &name(count)).clicked() {
                    wanted = Some(count);
                    ui.close();
                }
            }
        });
        ui.add_space(4.);
        let mut hint = tr("Games use the first threads most. The last ones keep HallJoy out of their way.").to_owned();
        if !self.processors.chosen.is_empty() {
            let list: Vec<_> = self.processors.chosen.iter().map(|thread| thread.number.to_string()).collect();
            hint = format!("{hint}\nCPU {}", list.join(", "));
        }
        widgets::ink_label(ui, &hint, widgets::MUTED);
        ui.add_space(12.);
        if let Some(count) = wanted && count != self.processors.count {
            let result = self.processors.apply(count)
                .and_then(|()| self.edit_preferences(|global| global.set(SECTION, LAST_THREADS, count)));
            self.result(result);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn threads(speeds: &[u32]) -> Vec<Thread> {
        speeds.iter().enumerate().map(|(n, &speed)| Thread { number: n as u32, speed, id: 256 + n as u32 }).collect()
    }

    #[test]
    fn the_last_fast_threads_are_chosen() {
        let numbers = |all: &[Thread], count| last(all, count).iter().map(|thread| thread.number).collect::<Vec<_>>();
        let even = threads(&[0; 32]);
        assert_eq!(numbers(&even, 2), [30, 31]);
        assert_eq!(numbers(&even, 4), [28, 29, 30, 31]);
        // Fast cores first, then slow ones: input must not move to the slow ones.
        let mixed = threads(&[&[1; 16][..], &[0; 16][..]].concat());
        assert_eq!(numbers(&mixed, 2), [14, 15]);
        // The order of the system's list does not matter.
        let mut reversed = even;
        reversed.reverse();
        assert_eq!(numbers(&reversed, 2), [30, 31]);
    }

    #[test]
    fn a_choice_always_leaves_other_threads() {
        assert!(last(&threads(&[0; 8]), 8).is_empty());
        assert!(last(&threads(&[0; 32]), 0).is_empty());
        assert!(last(&[], 2).is_empty());
    }

    #[test]
    fn an_isolated_window_and_an_unknown_value_change_nothing() {
        let mut doc = ProfileDocument::default();
        for (value, isolated) in [("2", true), ("3", false), ("x", false), ("-2", false)] {
            doc.set(SECTION, LAST_THREADS, value);
            let state = Processors::read(&doc, isolated);
            assert_eq!((state.count, state.chosen.len()), (0, 0));
        }
    }
}
