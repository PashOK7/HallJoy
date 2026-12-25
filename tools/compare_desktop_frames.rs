//! Compare the eight deterministic frames produced by desktop_measure.rs.
//! This accepts only that fixture's P6 format. Never capture the live desktop.
use std::io::{self, Read};
use std::path::Path;

const TABS: [&str; 8] = [
    "Remap", "Keyboard", "Mouse", "Tester", "Global", "Overlay", "Profiles", "Midi",
];
const HEADER: &[u8] = b"P6\n945 904\n255\n";
const BYTES: usize = 945 * 904 * 3;
const BODY_Y: usize = 328;

fn frame(mut input: impl Read) -> io::Result<Vec<u8>> {
    let mut header = [0; HEADER.len()];
    input.read_exact(&mut header)?;
    if header != HEADER {
        return Err(io::Error::other("expected the 945x904 RGB fixture"));
    }
    let mut bytes = vec![0; BYTES];
    input.read_exact(&mut bytes)?;
    if input.read(&mut [0])? != 0 {
        return Err(io::Error::other("unexpected data following the fixture"));
    }
    Ok(bytes)
}

fn load(dir: &Path, tab: &str) -> io::Result<Vec<u8>> {
    let path = dir.join(format!("{tab}.ppm"));
    std::fs::File::open(&path)
        .and_then(frame)
        .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))
}

#[derive(Default, Debug, PartialEq)]
struct Delta {
    changed: usize,
    above_ten: usize,
    channel_sum: u64,
}

fn compare(a: &[u8], b: &[u8]) -> Delta {
    assert_eq!(a.len(), b.len());
    assert_eq!(a.len() % 3, 0);
    let mut delta = Delta::default();
    for (a, b) in a.chunks_exact(3).zip(b.chunks_exact(3)) {
        let r = a[0].abs_diff(b[0]);
        let g = a[1].abs_diff(b[1]);
        let b = a[2].abs_diff(b[2]);
        let max = r.max(g).max(b);
        delta.changed += usize::from(max != 0);
        delta.above_ten += usize::from(max > 10);
        delta.channel_sum += u64::from(r) + u64::from(g) + u64::from(b);
    }
    delta
}

type Bounds = [usize; 4];
const LABELS: [&str; 7] = ["LMB", "RMB", "MMB", "X1", "X2", "W+", "W-"];

#[derive(Default)]
struct Regions {
    bottom: [usize; 8],
    buttons: [[Option<Bounds>; 7]; 8],
}

// The compact fixture puts the preview at the client origin. Neutral text
// is bright. Frames, the tab glow and the mouse shell do not pass this mask.
fn label_bounds(frame: &[u8], [l, t, r, b]: Bounds, slot: usize) -> io::Result<Bounds> {
    let mut ink = [r, b, l, t];
    let mut upper_right = false;
    for y in t..b {
        for x in l..r {
            let at = (945 * y + x) * 3;
            let pixel = &frame[at..at + 3];
            let low = *pixel.iter().min().unwrap();
            if low <= 125 || pixel.iter().max().unwrap() - low >= 5 {
                continue;
            }
            ink[0] = ink[0].min(x);
            ink[1] = ink[1].min(y);
            ink[2] = ink[2].max(x + 1);
            ink[3] = ink[3].max(y + 1);
            upper_right |= x >= l + 2 * (r - l) / 3 && y < (t + b) / 2;
        }
    }
    if ink[0] >= ink[2] || ink[0] <= l || ink[1] <= t || ink[2] >= r || ink[3] >= b {
        return Err(io::Error::other("missing or clipped mouse label"));
    }
    // LMB, RMB and MMB end with a capital B. An ellipsis can have almost
    // the same width, but leaves the upper part of the last third blank.
    if slot < 3 && !upper_right {
        return Err(io::Error::other("mouse label missing its final capital"));
    }
    Ok(ink)
}

// Compare hit regions independently of antialiasing and font outlines. The
// preview uses local coordinates. Only tabs can locate the client-space split.
fn geometry(input: &str) -> io::Result<Regions> {
    let bad = || io::Error::other("invalid or incomplete K4 HE geometry");
    let mut regions = Regions::default();
    let mut seen = std::collections::BTreeSet::new();
    let mut counts = [[0; 3]; 8];
    for line in input.lines() {
        let mut row = line.split('\t');
        let page = row.next().ok_or_else(bad)?;
        let tab = TABS.iter().position(|&s| s == page).ok_or_else(bad)?;
        let kind = match row.next() {
            Some("key") => 0,
            Some("mouse") => 1,
            Some("tab") => 2,
            _ => return Err(bad()),
        };
        let mut number = || {
            row.next()
                .and_then(|v| v.parse::<usize>().ok())
                .ok_or_else(bad)
        };
        let id = number()?;
        let tabs = if page == "Midi" { 8 } else { 7 };
        if ![0..100, 100..107, 0..tabs][kind].contains(&id) {
            return Err(bad());
        }
        let (l, t, r, b) = (number()?, number()?, number()?, number()?);
        if row.next().is_some()
            || !seen.insert((tab, kind, id))
            || !(l < r && r <= 945 && t < b && b < 904)
        {
            return Err(bad());
        }
        counts[tab][kind] += 1;
        if kind == 1 {
            regions.buttons[tab][id - 100] = Some([l, t, r, b]);
        } else if kind == 2 {
            regions.bottom[tab] = regions.bottom[tab].max(b);
        }
    }
    let mouse = counts[0][1];
    if !matches!(mouse, 0 | 7)
        || counts
            .iter()
            .zip(TABS)
            .any(|(row, page)| *row != [100, mouse, if page == "Midi" { 8 } else { 7 }])
    {
        return Err(bad());
    }
    Ok(regions)
}

fn read_geometry(dir: &Path) -> io::Result<String> {
    let mut data = String::new();
    std::fs::File::open(dir.join("geometry.tsv"))?
        .take(65537)
        .read_to_string(&mut data)?;
    if data.len() > 65536 {
        return Err(io::Error::other("oversized geometry.tsv"));
    }
    Ok(data)
}

fn matching_geometry(a: &str, b: &str) -> io::Result<Regions> {
    let regions = geometry(a)?;
    if a != b {
        let row = a.lines().zip(b.lines()).take_while(|(a, b)| a == b).count();
        return Err(io::Error::other(format!(
            "hit regions differ at row {}: {:?} vs {:?}",
            row + 1,
            a.lines().nth(row),
            b.lines().nth(row),
        )));
    }
    Ok(regions)
}

fn main() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let usage = || {
        io::Error::other(
            "compare_desktop_frames <reference> <candidate> [--exact] [--geometry] [--mouse-labels]",
        )
    };
    let reference = args.next().ok_or_else(usage)?;
    let candidate = args.next().ok_or_else(usage)?;
    let (mut exact, mut check_regions, mut labels) = (false, false, false);
    for arg in args {
        if arg == "--exact" && !exact {
            exact = true;
        } else if arg == "--geometry" && !check_regions {
            check_regions = true;
        } else if arg == "--mouse-labels" && !labels {
            labels = true;
        } else {
            return Err(usage());
        }
    }
    let regions = if check_regions || labels {
        let a = read_geometry(Path::new(&reference))?;
        let b = read_geometry(Path::new(&candidate))?;
        let regions = matching_geometry(&a, &b)?;
        println!("geometry=identical records={}", a.lines().count());
        regions
    } else {
        Regions {
            bottom: [BODY_Y; 8],
            ..Regions::default()
        }
    };
    let mut changed = 0;
    let mut label_pairs = 0;
    for (page, tab) in TABS.into_iter().enumerate() {
        let split = regions.bottom[page] * 945 * 3;
        let a = load(Path::new(&reference), tab)?;
        let b = load(Path::new(&candidate), tab)?;
        if labels {
            for (slot, label) in LABELS.iter().enumerate() {
                let rect = regions.buttons[page][slot].ok_or_else(|| {
                    io::Error::other("--mouse-labels requires the ru-mouse fixture")
                })?;
                let inspect = |frame: &[u8], which: &str| {
                    label_bounds(frame, rect, slot).map_err(|error| {
                        io::Error::other(format!("{tab} {label} {which}: {error}"))
                    })
                };
                let left = inspect(&a, "reference")?;
                let right = inspect(&b, "candidate")?;
                if left.into_iter().zip(right).any(|(x, y)| x.abs_diff(y) > 1) {
                    return Err(io::Error::other(format!(
                        "{tab} {label} text bounds differ: {left:?} vs {right:?}"
                    )));
                }
                label_pairs += 1;
            }
        }
        for (area, range) in [("preview_tabs", 0..split), ("body", split..BYTES)] {
            let count = range.len();
            let d = compare(&a[range.clone()], &b[range]);
            changed += d.changed;
            println!(
                "{tab} {area} pixels={} changed={} above_10={} mean_abs_rgb={:.4}",
                count / 3,
                d.changed,
                d.above_ten,
                d.channel_sum as f64 / count as f64
            );
        }
    }
    if labels {
        println!("mouse_label_pairs={label_pairs} tolerance_px=1");
    }
    if exact && changed != 0 {
        return Err(io::Error::other(format!("{changed} nonidentical pixels")));
    }
    println!(
        "frames={} changed={changed} exact={}",
        TABS.len(),
        changed == 0
    );
    Ok(())
}

#[test]
fn one_count_per_pixel_and_threshold_is_strict() {
    let a = [0, 0, 0, 10, 10, 10, 255, 13, 30, 3, 4, 5];
    let b = [0, 0, 0, 10, 20, 10, 0, 25, 30, 3, 4, 16];
    assert_eq!(
        compare(&a, &b),
        Delta {
            changed: 3,
            above_ten: 2,
            channel_sum: 288
        }
    );
    assert_eq!(compare(&b, &a), compare(&a, &b));
    assert_eq!(compare(&a, &a), Delta::default());
}

#[test]
fn reject_partial_and_foreign_frames() {
    assert!(frame(&b"P6\n940 904\n255\n"[..]).is_err());
    assert!(frame(HEADER).is_err());
    let mut bytes = HEADER.to_vec();
    bytes.resize(HEADER.len() + BYTES, 128);
    assert_eq!(frame(&bytes[..]).unwrap().len(), BYTES);
    bytes.push(128);
    assert!(frame(&bytes[..]).is_err());
}

#[test]
fn hit_testing_is_strict_with_or_without_mouse() {
    for buttons in [0, 7] {
        let mut data = String::new();
        for page in TABS {
            for (kind, count) in [
                ("key", 100),
                ("mouse", buttons),
                ("tab", if page == "Midi" { 8 } else { 7 }),
            ] {
                for index in 0..count {
                    let n = if kind == "mouse" { 100 + index } else { index };
                    data.push_str(&format!("{page}\t{kind}\t{n}\t5\t6\t8\t9\n"));
                }
            }
        }
        assert_eq!(matching_geometry(&data, &data).unwrap().bottom, [9; 8]);
        assert!(geometry(&data.replacen("key\t0\t", "key\t100\t", 1)).is_err());
        assert!(geometry(&data.replacen("tab\t0\t", "tab\t7\t", 1)).is_err());
        if buttons == 7 {
            assert!(geometry(&data.replacen("mouse\t100\t", "mouse\t99\t", 1)).is_err());
        }
        let moved = data.replacen("\t5\t", "\t4\t", 1);
        assert!(matching_geometry(&data, &moved).is_err());
        let lost = data.split_once('\n').unwrap().1;
        assert!(matching_geometry(lost, lost).is_err());
        assert!(geometry(&data.replacen("key\t1\t", "key\t0\t", 1)).is_err());
        assert!(geometry(&data.replacen("\t9\n", "\t904\n", 1)).is_err());
    }
}

#[test]
fn label_check_catches_ellipsis_even_with_identical_outer_bounds() {
    let area = [4, 2, 30, 22];
    let mut rgb = vec![40; 945 * 22 * 3];
    let dot = |data: &mut [u8], x: usize, y: usize| {
        let i = (945 * y + x) * 3;
        data[i..i + 3].fill(235);
    };
    assert!(label_bounds(&rgb, area, 0).is_err());
    // One tall letter and three low dots. W- can legitimately be low at the right.
    for y in 8..17 {
        dot(&mut rgb, 7, y);
    }
    for x in [15, 20, 26] {
        dot(&mut rgb, x, 16);
    }
    assert!(label_bounds(&rgb, area, 0).is_err());
    let bounds = label_bounds(&rgb, area, 6).unwrap();
    dot(&mut rgb, 25, 8);
    assert_eq!(bounds, label_bounds(&rgb, area, 0).unwrap());
    dot(&mut rgb, 29, 11);
    assert!(label_bounds(&rgb, area, 0).is_err());
}
