//! Keep the threads of HallJoy on chosen processor threads.
use std::{io, sync::OnceLock};

use crate::desktop::processors::Thread;

const PASSES: usize = 8;

/// What the system allowed at the start, for example inside a container.
static ALLOWED: OnceLock<Vec<u32>> = OnceLock::new();

fn allowed() -> io::Result<&'static [u32]> {
    if let Some(list) = ALLOWED.get() { return Ok(list); }
    // SAFETY: a zeroed set is valid, and the kernel fills at most its size.
    let list = unsafe {
        let mut set: libc::cpu_set_t = std::mem::zeroed();
        if libc::sched_getaffinity(0, size_of_val(&set), &mut set) != 0 { return Err(io::Error::last_os_error()); }
        (0..libc::CPU_SETSIZE as usize).filter(|&n| libc::CPU_ISSET(n, &set)).map(|n| n as u32).collect()
    };
    Ok(ALLOWED.get_or_init(|| list))
}

/// Numbers in the kernel's notation, such as `0-7,16`.
fn numbers(text: &str) -> Vec<u32> {
    text.trim().split(',').filter_map(|part| {
        let (first, last) = part.split_once('-').unwrap_or((part, part));
        Some(first.parse::<u32>().ok()?..=last.parse().ok()?)
    }).flatten().collect()
}

pub(crate) fn threads() -> io::Result<Vec<Thread>> {
    // Intel processors with two kinds of cores list the fast ones here.
    let fast = std::fs::read_to_string("/sys/devices/cpu_core/cpus").map(|text| numbers(&text)).unwrap_or_default();
    Ok(allowed()?.iter().map(|&number| {
        // ARM processors give each core a relative capacity instead.
        let capacity = std::fs::read_to_string(format!("/sys/devices/system/cpu/cpu{number}/cpu_capacity"));
        let speed = capacity.ok().and_then(|text| text.trim().parse().ok()).unwrap_or(u32::from(fast.contains(&number)));
        Thread { number, speed, id: number }
    }).collect())
}

pub(crate) fn apply(chosen: &[Thread]) -> io::Result<()> {
    // SAFETY: a zeroed set is valid and every number is below its size.
    let mut set: libc::cpu_set_t = unsafe { std::mem::zeroed() };
    let ids: Vec<_> = if chosen.is_empty() { allowed()?.to_vec() } else { chosen.iter().map(|thread| thread.id).collect() };
    for id in ids { unsafe { libc::CPU_SET(id as usize, &mut set); } }
    // New threads inherit the choice, the running ones are listed by the kernel. A
    // thread that was just started by one not yet moved is found in the next pass.
    for _ in 0..PASSES {
        let mut moved = false;
        for task in std::fs::read_dir("/proc/self/task")? {
            let Some(task) = task?.file_name().to_str().and_then(|name| name.parse().ok()) else { continue };
            // SAFETY: both calls use a set of exactly the given size.
            let failed = unsafe {
                let mut old: libc::cpu_set_t = std::mem::zeroed();
                if libc::sched_getaffinity(task, size_of_val(&old), &mut old) == 0 && libc::CPU_EQUAL(&old, &set) { continue; }
                libc::sched_setaffinity(task, size_of_val(&set), &set) != 0
            };
            let error = io::Error::last_os_error();
            // ESRCH: this thread has just ended.
            if failed && error.raw_os_error() != Some(libc::ESRCH) { return Err(error); }
            moved |= !failed;
        }
        if !moved { break; }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kernel_lists_are_read_and_a_choice_can_be_taken_back() {
        assert_eq!(numbers("0-3,8,10-11\n"), [0, 1, 2, 3, 8, 10, 11]);
        assert!(numbers("\n").is_empty());
        let now = || unsafe {
            let mut set: libc::cpu_set_t = std::mem::zeroed();
            assert_eq!(libc::sched_getaffinity(0, size_of_val(&set), &mut set), 0);
            (0..libc::CPU_SETSIZE as usize).filter(|&n| libc::CPU_ISSET(n, &set)).map(|n| n as u32).collect::<Vec<_>>()
        };
        let all = threads().unwrap();
        assert_eq!(all.iter().map(|thread| thread.id).collect::<Vec<_>>(), now());
        apply(&all[all.len() - 1..]).unwrap();
        assert_eq!(now(), [all.last().unwrap().id]);
        assert_eq!(std::thread::spawn(now).join().unwrap(), [all.last().unwrap().id]);
        apply(&[]).unwrap();
        assert_eq!(now().len(), all.len());
    }
}
