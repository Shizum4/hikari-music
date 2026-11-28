use std::time::{Duration, Instant};

use gpui::App;
use state::Sonora;

/// How often freed heap pages go back to the kernel. The first time comes after half of it, while
/// startup is still settling.
const INTERVAL: Duration = Duration::from_secs(10);
/// When clean file pages are shed after launch: once the renderer and drivers are up, again once
/// the first screen has loaded, and once more after the first minute.
const FIRST_SHEDS: [Duration; 3] = [
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(60),
];
/// How often clean file pages are shed after the first time.
const SHED_EVERY: Duration = Duration::from_secs(600);

/// Caps glibc at two malloc arenas and sends every block of 256 KiB or more straight to mmap.
/// Without it each of the many worker threads keeps its own fragmented arena, and freed decode
/// buffers stay resident. Call it first thing in `main`, before any thread exists.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub fn tune() {
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 2);
        libc::mallopt(libc::M_MMAP_THRESHOLD, 256 * 1024);
        libc::mallopt(libc::M_TRIM_THRESHOLD, 1024 * 1024);
    }
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub fn tune() {}

const NVIDIA_ICD: &str = "/usr/share/vulkan/icd.d/nvidia_icd.json";
const NVIDIA_EGL: &str = "/usr/share/glvnd/egl_vendor.d/10_nvidia.json";

/// On a machine whose only GPU runs the NVIDIA driver, points the Vulkan loader and glvnd at
/// NVIDIA alone. GPUI asks for Vulkan and GL adapters, so otherwise every installed ICD is
/// loaded too: Mesa's radeon ICD maps libLLVM (~25 MiB) and Mesa EGL maps libgallium, for
/// adapters that can never be picked. A user-set value always wins. Call it before any thread
/// exists.
/// shortcut: hybrid laptops (iGPU + NVIDIA) are left alone, the compositor may run on the iGPU.
#[cfg(target_os = "linux")]
pub fn only_gpu_driver() {
    if !nvidia_only(std::path::Path::new("/sys/class/drm")) {
        return;
    }
    for (key, file) in [
        ("VK_DRIVER_FILES", NVIDIA_ICD),
        ("VK_ICD_FILENAMES", NVIDIA_ICD),
        ("__EGL_VENDOR_LIBRARY_FILENAMES", NVIDIA_EGL),
    ] {
        if std::env::var_os(key).is_none() && std::path::Path::new(file).exists() {
            // Safe: called first thing in main, before any other thread reads the environment.
            unsafe { std::env::set_var(key, file) };
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub fn only_gpu_driver() {}

/// Whether every `card*` under `drm` is bound to the `nvidia` driver, and there is one.
#[cfg(target_os = "linux")]
fn nvidia_only(drm: &std::path::Path) -> bool {
    let Ok(entries) = std::fs::read_dir(drm) else {
        return false;
    };
    let drivers: Vec<String> = entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.strip_prefix("card")
                .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
        })
        .map(|entry| {
            std::fs::read_link(entry.path().join("device/driver"))
                .ok()
                .and_then(|link| {
                    link.file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                })
                .unwrap_or_default()
        })
        .collect();
    !drivers.is_empty() && drivers.iter().all(|driver| driver == "nvidia")
}

/// Gives freed heap and clean file pages back to the kernel every `INTERVAL`, but only while
/// nobody is watching the window. A trim holds a malloc arena locked while it walks the heap and
/// every page it returns faults back in on the next allocation, so a trim under an animating
/// window drops frames. Work skipped while the window is watched waits for the next quiet tick.
pub fn watch(cx: &mut App) {
    cx.spawn(async move |cx| {
        let started = Instant::now();
        let mut sheds = FIRST_SHEDS.into_iter();
        let mut shed_at = sheds.next().unwrap_or(SHED_EVERY);
        let mut wait = INTERVAL / 2;
        loop {
            cx.background_executor().timer(wait).await;
            wait = INTERVAL;
            if log::log_enabled!(log::Level::Debug) {
                let probed = cx
                    .background_executor()
                    .spawn(async { (footprint().unwrap_or_default(), resident()) })
                    .await;
                cx.update(|cx| report(probed, cx));
            }
            if cx.update(|cx| Sonora::global(cx).wake.read(cx).watched()) {
                continue;
            }
            let shedding = started.elapsed() >= shed_at;
            if shedding {
                shed_at = sheds
                    .next()
                    .unwrap_or_else(|| started.elapsed() + SHED_EVERY);
            }
            cx.background_executor()
                .spawn(async move {
                    release();
                    if shedding {
                        shed();
                    }
                })
                .detach();
        }
    })
    .detach();
}

fn report(probed: (Footprint, Option<usize>), cx: &mut App) {
    let (footprint, resident) = probed;
    let (entries, bytes) = ui::artwork_usage(cx).unwrap_or((0, 0));
    let queue = Sonora::global(cx).queue.read(cx);
    let past = queue.past().len();
    let ahead = queue.upcoming().len() + queue.similar().len();

    log::debug!(
        "memory: rss {}, heap {}, gpu {}, file {}, artwork {entries} entries / {}, queue {past} past / {ahead} ahead",
        resident.map_or_else(|| "unknown".to_owned(), mib),
        mib(footprint.heap),
        mib(footprint.gpu),
        mib(footprint.file),
        mib(bytes)
    );
}

#[derive(Default)]
struct Footprint {
    heap: usize,
    gpu: usize,
    file: usize,
}

#[cfg(target_os = "linux")]
enum Bucket {
    Heap,
    Gpu,
    File,
}

#[cfg(target_os = "linux")]
fn footprint() -> Option<Footprint> {
    Some(tally(&std::fs::read_to_string("/proc/self/smaps").ok()?))
}

#[cfg(target_os = "linux")]
fn tally(smaps: &str) -> Footprint {
    const GPU: [&str; 6] = [
        "/dev/dri",
        "/dev/nvidia",
        "memfd:",
        "dmabuf",
        "/SYSV",
        "amdgpu",
    ];

    let mut footprint = Footprint::default();
    let mut bucket = Bucket::Heap;

    for line in smaps.lines() {
        if let Some(path) = mapping(line) {
            bucket = match path {
                _ if GPU.iter().any(|kind| path.contains(kind)) => Bucket::Gpu,
                "" => Bucket::Heap,
                _ if path.starts_with('[') => Bucket::Heap,
                _ => Bucket::File,
            };
            continue;
        }
        if let Some(rest) = line.strip_prefix("Rss:") {
            let bytes = rest
                .split_whitespace()
                .next()
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(0)
                * 1024;

            match bucket {
                Bucket::Heap => footprint.heap += bytes,
                Bucket::Gpu => footprint.gpu += bytes,
                Bucket::File => footprint.file += bytes,
            }
        }
    }

    footprint
}

#[cfg(target_os = "linux")]
fn mapping(line: &str) -> Option<&str> {
    let mut fields = line.split_whitespace();
    let range = fields.next()?;
    let perms = fields.next()?;
    if !range.contains('-') || perms.len() != 4 {
        return None;
    }
    if !perms.ends_with('p') && !perms.ends_with('s') {
        return None;
    }

    Some(fields.nth(3).unwrap_or(""))
}

#[cfg(not(target_os = "linux"))]
fn footprint() -> Option<Footprint> {
    None
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::tally;

    const SMAPS: &str = "\
55d0f4a00000-55d0f4a21000 rw-p 00000000 00:00 0                          [heap]
Rss:                 512 kB
7f9c00000000-7f9c04000000 rw-p 00000000 00:00 0
Rss:                2048 kB
VmFlags: rd wr mr mw me ac
7f9c10000000-7f9c10800000 rw-s 00000000 00:0f 1234       /dev/dri/renderD128
Rss:                4096 kB
7f9c20000000-7f9c20100000 rw-s 00000000 00:01 4321       /memfd:wayland-shm (deleted)
Rss:                1024 kB
7f9c30000000-7f9c30200000 r--p 00000000 103:02 99        /nix/store/libfoo.so
Rss:                 256 kB
7ffd12300000-7ffd12321000 rw-p 00000000 00:00 0          [stack]
Rss:                 128 kB
";

    #[test]
    fn every_mapping_lands_in_a_bucket() {
        let footprint = tally(SMAPS);

        assert_eq!(footprint.heap, (512 + 2048 + 128) * 1024);
        assert_eq!(footprint.gpu, (4096 + 1024) * 1024);
        assert_eq!(footprint.file, 256 * 1024);
    }

    #[test]
    fn only_a_lone_nvidia_gpu_counts() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let card = |name: &str, driver: &str| {
            let device = root.path().join(name).join("device");
            std::fs::create_dir_all(&device).unwrap();
            symlink(
                format!("/sys/bus/pci/drivers/{driver}"),
                device.join("driver"),
            )
            .unwrap();
        };
        assert!(!super::nvidia_only(root.path()));
        card("card1", "nvidia");
        std::fs::create_dir_all(root.path().join("card1-DP-3")).unwrap();
        assert!(super::nvidia_only(root.path()));
        card("card0", "i915");
        assert!(!super::nvidia_only(root.path()));
    }

    #[test]
    fn counters_ignore_lines_that_only_look_like_mappings() {
        let footprint = tally("VmFlags: rd wr mr mw me ac\nRss:  64 kB\n");

        assert_eq!(footprint.heap, 64 * 1024);
        assert_eq!(footprint.gpu, 0);
        assert_eq!(footprint.file, 0);
    }
}

fn mib(bytes: usize) -> String {
    format!("{:.1} MiB", bytes as f64 / (1024. * 1024.))
}

/// Returns the free pages of every malloc arena to the kernel.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn release() {
    unsafe { libc::malloc_trim(0) };
}

#[cfg(target_os = "macos")]
fn release() {
    unsafe extern "C" {
        fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
    }
    // A null zone with no goal asks every zone to give back all it can.
    unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
}

#[cfg(not(any(all(target_os = "linux", target_env = "gnu"), target_os = "macos")))]
fn release() {}

/// Pages out the clean pages of every read-only file mapping from the resident set: code
/// and data of the executable and its libraries that startup touched once. Whatever is still
/// in use faults back in on its next access. A mapping holding any copied-on-write page is
/// skipped.
///
/// Everything uses `PAGEOUT`, which never discards anything: the pages go to swap instead of
/// being dropped, so this stays safe even if the backing file was replaced while running.
/// `DONTNEED` was tried here before and crashed the process in `dlopen` (see the `shed`
/// coredumps), so the `dlopen` hold this used to take on GPU drivers is gone too.
#[cfg(target_os = "linux")]
fn shed() {
    let Ok(smaps) = std::fs::read_to_string("/proc/self/smaps") else {
        return;
    };
    let mut current: Option<(usize, usize)> = None;
    for line in smaps.lines() {
        if let Some(path) = mapping(line) {
            current = None;
            let mut fields = line.split_whitespace();
            let (Some(range), Some(perms)) = (fields.next(), fields.next()) else {
                continue;
            };
            if !path.starts_with('/') || path.starts_with("/dev/") || perms.contains('w') {
                continue;
            }
            current = range.split_once('-').and_then(|(start, end)| {
                Some((
                    usize::from_str_radix(start, 16).ok()?,
                    usize::from_str_radix(end, 16).ok()?,
                ))
            });
            continue;
        }
        let Some(rest) = line.strip_prefix("Anonymous:") else {
            continue;
        };
        let Some((start, end)) = current.take() else {
            continue;
        };
        if rest.split_whitespace().next() != Some("0") {
            continue;
        }
        let (address, length) = (start as *mut libc::c_void, end - start);
        unsafe { libc::madvise(address, length, libc::MADV_PAGEOUT) };
    }
}

#[cfg(not(target_os = "linux"))]
fn shed() {}

#[cfg(target_os = "linux")]
fn resident() -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|line| line.starts_with("VmRSS:"))?;
    let kib: usize = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kib * 1024)
}

#[cfg(not(target_os = "linux"))]
fn resident() -> Option<usize> {
    None
}
