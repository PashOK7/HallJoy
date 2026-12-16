//! BY addressed sampling. The driver owns the transport and supplies time in µs.
//! The planner reserves matrix coverage before ranking already active keys.
const BATCH: usize = 9;
const MAX: usize = 255;
const TARGET: [u64; 5] = [1500, 2500, 5000, 8000, 45000];
const DEADLINE: [u64; 5] = [5000, 8000, 10000, 15000, 50000];
const WEIGHT: [f64; 5] = [1.35, 1.15, 1.0, 0.8, 0.25];

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Key {
    pub id: u8,
    pub hid: u16,
    raw: u16,
    activity: u16,
    last: u64,
    changed: u64,
    recent: u64,
    seen: bool,
    pub bound: bool,
    selected: bool,
}

#[derive(Default)]
#[repr(C)]
pub(crate) struct Plan {
    pub ids: [u8; BATCH],
    classes: [u8; BATCH],
    pub count: usize,
}
#[derive(Default)]
#[repr(C)]
pub(crate) struct Stats {
    counts: [u32; 5],
    ages: [u64; 3],
    misses: u64,
}

impl Key {
    #[cfg(feature = "portable-hid-catalog")]
    pub(crate) fn new(id: u8, hid: u16) -> Self {
        Self {
            id,
            hid,
            ..Default::default()
        }
    }
    fn class(&self, now: u64) -> usize {
        if self.bound {
            0
        } else if self.seen && self.changed != 0 && now.wrapping_sub(self.changed) <= 30000 {
            1
        } else if self.activity >= 8 {
            2
        } else if self.seen && now < self.recent {
            3
        } else {
            4
        }
    }
    pub fn sample(&mut self, now: u64, raw: u16, activity: u16) {
        if !self.seen || self.activity.abs_diff(activity) >= 2 || self.raw.abs_diff(raw) >= 12 {
            self.changed = now;
            self.recent = now.saturating_add(100000);
        }
        if activity >= 8 {
            self.recent = self.recent.max(now.saturating_add(100000));
        }
        self.raw = raw;
        self.activity = activity;
        self.last = now;
        self.seen = true;
    }
}

fn append(plan: &mut Plan, k: &mut Key, class: usize, now: u64, misses: &mut u64) {
    if k.seen && now.saturating_sub(k.last) >= DEADLINE[class] {
        *misses = misses.saturating_add(1);
    }
    k.selected = true;
    plan.ids[plan.count] = k.id;
    plan.classes[plan.count] = class as u8;
    plan.count += 1;
}

pub(crate) fn build(keys: &mut [Key], now: u64, limit: usize, misses: &mut u64) -> Plan {
    let capacity = limit.min(BATCH).min(keys.len());
    let mut plan = Plan::default();
    if capacity == 0 || keys.len() > MAX {
        return plan;
    }
    let mut classes = [0u8; MAX];
    let mut live = 0;
    let mut pending = false;
    for (k, c) in keys.iter_mut().zip(&mut classes) {
        k.selected = false;
        *c = k.class(now) as u8;
        if (1..=3).contains(c) {
            live += 1;
        }
        pending |= !k.seen;
    }
    if pending {
        for bound in [true, false] {
            for key in keys.iter_mut().filter(|k| !k.seen && k.bound == bound) {
                append(&mut plan, key, key.class(now), now, misses);
                if plan.count == capacity {
                    return plan;
                }
            }
        }
        return plan;
    }
    // Classify once per request. Preserve physical order for equal scores.
    for (phase, budget) in [
        (0, 2),
        (1, usize::from(live > 0) + usize::from(live > 9)),
        (2, capacity),
        (0, capacity),
    ] {
        for _ in 0..budget {
            if plan.count == capacity {
                return plan;
            }
            let mut best = None;
            let mut highest = -1.0;
            for (i, key) in keys.iter().enumerate() {
                let c = classes[i] as usize;
                if key.selected || (c == 4) != (phase == 0) || (phase == 1 && c == 0) {
                    continue;
                }
                let age = now.saturating_sub(key.last) as f64;
                let score = match phase {
                    0 => age,
                    1 => WEIGHT[c] * age / TARGET[c] as f64,
                    _ => {
                        let urgency = age / DEADLINE[c] as f64;
                        WEIGHT[c] * (age / TARGET[c] as f64)
                            + if urgency >= 1.0 {
                                1000.0 + urgency
                            } else {
                                0.0
                            }
                    }
                };
                if score > highest {
                    highest = score;
                    best = Some(i);
                }
            }
            let Some(i) = best else {
                break;
            };
            append(&mut plan, &mut keys[i], classes[i] as usize, now, misses);
        }
    }
    plan
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_addressed_plan_v1(
    keys: &mut [Key; MAX],
    n: usize,
    now: u64,
    limit: usize,
    misses: &mut u64,
    out: &mut Plan,
) {
    *out = build(&mut keys[..n.min(MAX)], now, limit, misses);
}
#[unsafe(no_mangle)]
extern "C" fn halljoy_addressed_observe_v1(
    keys: &mut [Key; MAX],
    n: usize,
    id: u8,
    raw: u16,
    activity: u16,
    now: u64,
    measured: bool,
) {
    if let Some(key) = keys.iter_mut().take(n).find(|k| k.id == id) {
        if measured {
            key.sample(now, raw, activity);
        } else {
            key.last = now;
            key.seen = true;
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn halljoy_addressed_stats_v1(
    keys: &[Key; MAX],
    n: usize,
    now: u64,
    misses: u64,
    out: &mut Stats,
) {
    *out = Stats {
        misses,
        ..Default::default()
    };
    for k in keys.iter().take(n) {
        let c = k.class(now);
        out.counts[c] += 1;
        if k.seen {
            let i = if c == 0 {
                0
            } else if c == 4 {
                2
            } else {
                1
            };
            out.ages[i] = out.ages[i].max(now.saturating_sub(k.last));
        }
    }
}

#[test]
fn addressed_schedule_covers_the_matrix_and_reserves_live_slots() {
    assert_eq!(std::mem::size_of::<Key>(), 40);
    assert_eq!(std::mem::size_of::<Stats>(), 56);
    let mut keys = [Key::default(); MAX];
    for (i, k) in keys.iter_mut().enumerate() {
        k.id = i as u8 + 1;
        k.bound = i >= 70;
    }
    let mut misses = 0;
    let mut plan = Plan::default();
    let mut seen = [false; 82];
    for i in 0..10 {
        halljoy_addressed_plan_v1(&mut keys, 82, 1 + i * 1000, 9, &mut misses, &mut plan);
        if i == 0 {
            assert_eq!(plan.ids, [71, 72, 73, 74, 75, 76, 77, 78, 79]);
        }
        for &id in &plan.ids[..plan.count] {
            assert!(!seen[id as usize - 1]);
            seen[id as usize - 1] = true;
            halljoy_addressed_observe_v1(&mut keys, 82, id, 1000, 0, 1 + i * 1000, true);
        }
    }
    assert!(seen.iter().all(|&b| b));
    keys[0].sample(120000, 900, 80);
    let mut coverage = [false; 82];
    for i in 0..36 {
        let now = 121000 + i * 1000;
        halljoy_addressed_plan_v1(&mut keys, 82, now, 99, &mut misses, &mut plan);
        assert_eq!(plan.count, 9);
        assert_eq!(&plan.classes[..2], &[4, 4]);
        assert_eq!(plan.ids[2], 1);
        for (index, &id) in plan.ids.iter().enumerate() {
            assert!(!plan.ids[..index].contains(&id));
            coverage[id as usize - 1] = true;
            halljoy_addressed_observe_v1(&mut keys, 82, id, 0, 0, now, false);
        }
    }
    assert!(coverage.iter().all(|&b| b));
    let mut stats = Stats::default();
    halljoy_addressed_stats_v1(&keys, 82, 156000, misses, &mut stats);
    assert_eq!(stats.counts, [12, 0, 1, 0, 69]);
    assert!(stats.misses > 0);
    assert_eq!(build(&mut keys, 0, 0, &mut misses).count, 0);
}
