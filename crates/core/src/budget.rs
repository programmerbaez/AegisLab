//! Presupuesto cooperativo por hilo del inventario integrado. No habilita código externo.
use std::{
    cell::RefCell,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

struct Budget {
    deadline: Instant,
    slice: Instant,
    cpu: u8,
    bytes: u64,
}

thread_local! {
    static CURRENT: RefCell<Option<Budget>> = const { RefCell::new(None) };
}

const LIMIT: &str = "Presupuesto de recursos agotado o no verificable";

pub(crate) struct Guard;

impl Drop for Guard {
    fn drop(&mut self) {
        CURRENT.set(None);
    }
}

pub(crate) fn start(cpu: u8, mb: u32, duration: Duration) -> Result<Guard, String> {
    let bytes = u64::from(mb) * 1024 * 1024;
    if !(1..=100).contains(&cpu) || duration.is_zero() || resident().is_none_or(|n| n > bytes) {
        return Err(LIMIT.into());
    }
    let now = Instant::now();
    CURRENT.set(Some(Budget {
        deadline: now + duration,
        slice: now,
        cpu,
        bytes,
    }));
    Ok(Guard)
}

pub(crate) fn checkpoint(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("cancelled".into());
    }
    CURRENT.with_borrow_mut(|current| {
        let Some(b) = current else { return Ok(()) };
        let work = b.slice.elapsed();
        if Instant::now() >= b.deadline {
            return Err(LIMIT.into());
        }
        // Contar también la E/S como trabajo evita subestimar la CPU consumida.
        if work >= Duration::from_millis(5) {
            if resident().is_none_or(|n| n > b.bytes) {
                return Err(LIMIT.into());
            }
            let rest = work * u32::from(100 - b.cpu) / u32::from(b.cpu);
            let until = Instant::now() + rest;
            while Instant::now() < until {
                if cancel.load(Ordering::Relaxed) {
                    return Err("cancelled".into());
                }
                if Instant::now() >= b.deadline {
                    return Err(LIMIT.into());
                }
                std::thread::sleep(
                    until
                        .saturating_duration_since(Instant::now())
                        .min(Duration::from_millis(10)),
                );
            }
            b.slice = Instant::now();
        }
        Ok(())
    })
}

#[cfg(target_os = "macos")]
#[allow(deprecated)] // ABI de Mach ya disponible en libc para Monterey.
fn resident() -> Option<u64> {
    let mut info = std::mem::MaybeUninit::<libc::mach_task_basic_info>::uninit();
    let mut count = libc::MACH_TASK_BASIC_INFO_COUNT;
    // SAFETY: Mach recibe el tamaño del tipo de salida en palabras, no bytes.
    unsafe {
        let result = libc::task_info(
            libc::mach_task_self(),
            libc::MACH_TASK_BASIC_INFO,
            info.as_mut_ptr().cast(),
            &mut count,
        );
        (result == libc::KERN_SUCCESS && count == libc::MACH_TASK_BASIC_INFO_COUNT)
            .then(|| info.assume_init().resident_size)
    }
}

#[cfg(windows)]
fn resident() -> Option<u64> {
    #[repr(C)]
    struct Counters {
        size: u32,
        faults: u32,
        peak: usize,
        working_set: usize,
        other: [usize; 6],
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn K32GetProcessMemoryInfo(
            process: *mut std::ffi::c_void,
            out: *mut Counters,
            size: u32,
        ) -> i32;
    }
    let mut out = std::mem::MaybeUninit::<Counters>::uninit();
    // SAFETY: PROCESS_MEMORY_COUNTERS completo, solo para el proceso actual.
    unsafe {
        (K32GetProcessMemoryInfo(
            GetCurrentProcess(),
            out.as_mut_ptr(),
            std::mem::size_of::<Counters>() as u32,
        ) != 0)
            .then(|| out.assume_init().working_set as u64)
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn resident() -> Option<u64> {
    std::fs::read_to_string("/proc/self/status")
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))?
        .split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()?
        .checked_mul(1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_and_worker_reuse() {
        let cancel = AtomicBool::new(false);
        assert!(start(0, 256, Duration::from_secs(1)).is_err());
        assert!(start(100, 0, Duration::from_secs(1)).is_err());
        let guard = start(50, 65536, Duration::from_millis(1)).unwrap();
        std::thread::sleep(Duration::from_millis(2));
        assert!(checkpoint(&cancel).is_err());
        drop(guard);
        assert!(checkpoint(&cancel).is_ok());
        cancel.store(true, Ordering::Relaxed);
        assert!(checkpoint(&cancel).is_err());
    }
}
