use std::collections::VecDeque;
use std::path::Path;
use std::process::Command;

use crate::config::{AppConfig, PerfPreset};

#[derive(Debug, Clone)]
pub struct HardwareInfo {
    pub cpu_name: String,
    pub cpu_threads: usize,
    pub avx2: bool,
    pub ram_gb: u64,
    pub free_ram_gb: u64,
    pub pagefile_total_gb: u64,
    pub disk_free_gb: Option<u64>,
    pub gpu_name: String,
    pub gpu_driver: String,
    pub vram_mb: u64,
    pub is_laptop_gpu: bool,
    pub top_ram_hogs: Vec<(String, u64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadinessTier {
    Ultra4kRt,
    Target4kRt,
    QhdRt,
    Safe1080p,
}

impl ReadinessTier {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ultra4kRt => "4K 60fps RT Ready (Ultra)",
            Self::Target4kRt => "4K 60fps RT Ready (DLSS Perf + FG)",
            Self::QhdRt => "1440p 60fps RT Sweet Spot",
            Self::Safe1080p => "1080p Optimized (Low-VRAM Safe)",
        }
    }

    pub fn preset(self) -> PerfPreset {
        match self {
            Self::Ultra4kRt => PerfPreset::FourKQuality,
            Self::Target4kRt => PerfPreset::FourKPerformance,
            Self::QhdRt => PerfPreset::QhdBalanced,
            Self::Safe1080p => PerfPreset::LowVramSafe,
        }
    }
}

impl HardwareInfo {
    /// Instant zero-I/O placeholder used while background hardware detection runs.
    pub fn placeholder() -> Self {
        let cpu_threads = std::thread::available_parallelism().map_or(8, |n| n.get());
        Self {
            cpu_name: format!("{cpu_threads}-thread CPU"),
            cpu_threads,
            avx2: detect_avx2(),
            ram_gb: 16,
            free_ram_gb: 16,
            pagefile_total_gb: 0,
            disk_free_gb: None,
            gpu_name: "Detecting GPU...".to_string(),
            gpu_driver: String::new(),
            vram_mb: 0,
            is_laptop_gpu: false,
            top_ram_hogs: Vec::new(),
        }
    }

    pub fn detect(install_dir: &Path) -> Self {
        let cpu_threads = std::thread::available_parallelism().map_or(8, |n| n.get());
        let cpu_name = detect_cpu_name().unwrap_or_else(|| format!("{cpu_threads}-thread CPU"));
        let avx2 = detect_avx2();
        let (ram_gb, free_ram_gb, pagefile_total_gb) = detect_memory_gb();
        let disk_free_gb = detect_free_disk_gb(install_dir);
        let (gpu_name, vram_mb, gpu_driver) = detect_gpu();
        let is_laptop_gpu = looks_like_laptop_gpu(&gpu_name);
        let top_ram_hogs = detect_top_ram_hogs();
        Self {
            cpu_name,
            cpu_threads,
            avx2,
            ram_gb,
            free_ram_gb,
            pagefile_total_gb,
            disk_free_gb,
            gpu_name,
            gpu_driver,
            vram_mb,
            is_laptop_gpu,
            top_ram_hogs,
        }
    }

    pub fn readiness(&self) -> ReadinessTier {
        let g = self.gpu_name.to_ascii_lowercase();
        let high_end_name = g.contains("4090")
            || g.contains("5090")
            || g.contains("5080")
            || g.contains("4080")
            || g.contains("7900 xtx");
        if high_end_name || self.vram_mb >= 16_000 {
            ReadinessTier::Ultra4kRt
        } else if self.vram_mb >= 11_000 || g.contains("4070") || g.contains("3080") || g.contains("3090") || g.contains("9070") {
            ReadinessTier::Target4kRt
        } else if self.vram_mb >= 7_500 || self.vram_mb == 0 {
            ReadinessTier::QhdRt
        } else {
            ReadinessTier::Safe1080p
        }
    }

    /// Applies optimal Infinite v1.1.0 settings tailored to this machine's detected GPU, CPU & RAM.
    pub fn apply_auto_tune(&self, cfg: &mut AppConfig) -> String {
        let tier = self.readiness();
        cfg.apply_preset(tier.preset());
        let g = self.gpu_name.to_ascii_lowercase();
        if g.contains("nvidia") || g.contains("rtx") || g.contains("geforce") {
            cfg.upscaler = "dlss".into();
        } else if g.contains("radeon") || g.contains("amd") {
            cfg.upscaler = "fsr".into();
        } else if g.contains("arc") || g.contains("intel") {
            cfg.upscaler = "xess".into();
        } else {
            cfg.upscaler = "auto".into();
        }
        cfg.heap_ahead = self.ram_gb >= 24 && !self.is_laptop_gpu;
        cfg.descriptor_stripes = if self.cpu_threads >= 12 { 1 } else { 0 };
        cfg.defer_lists = if self.cpu_threads >= 12 { "on".into() } else { "auto".into() };
        cfg.async_compute = true;
        // Keep experimental flags OFF by default (VODKA v0.7.3 & SHADDER v10.0 baseline — avoids 2s relay stalls).
        cfg.submit_ahead = "off".into();
        cfg.hybrid_mem = "off".into();
        cfg.async_alloc_reset = false;
        cfg.driver_bg_low = false;
        cfg.residency_priority = true;
        cfg.record_order = true;
        cfg.hair_tile_shadows = true;
        cfg.rt_hold_frames = "auto".into();
        if self.vram_mb > 0 && self.vram_mb <= 8_500 {
            cfg.stream_budget = "2500".into();
        } else {
            cfg.stream_budget = "default".into();
        }
        let kind_note = if self.is_laptop_gpu { " [Laptop]" } else { "" };
        format!(
            "Auto-tuned for {}{} ({} GB RAM, {} threads) -> {}",
            self.gpu_name,
            kind_note,
            self.ram_gb,
            self.cpu_threads,
            tier.label()
        )
    }
}

fn detect_cpu_name() -> Option<String> {
    if cfg!(target_os = "linux") {
        let raw = std::fs::read_to_string("/proc/cpuinfo").ok()?;
        for line in raw.lines() {
            if let Some(val) = line.strip_prefix("model name")
                && let Some((_, name)) = val.split_once(':')
            {
                let clean = name.trim();
                if !clean.is_empty() {
                    return Some(clean.to_string());
                }
            }
        }
    } else {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            let mut reg = Command::new("reg");
            reg.args(["query", r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0", "/v", "ProcessorNameString"]);
            reg.creation_flags(0x0800_0000);
            if let Ok(out) = reg.output()
                && out.status.success()
            {
                let text = String::from_utf8_lossy(&out.stdout);
                for line in text.lines() {
                    if let Some((_, rhs)) = line.split_once("REG_SZ") {
                        let clean = rhs.trim();
                        if !clean.is_empty() {
                            return Some(clean.to_string());
                        }
                    }
                }
            }
        }
        if let Ok(id) = std::env::var("PROCESSOR_IDENTIFIER")
            && !id.trim().is_empty()
        {
            return Some(id.trim().to_string());
        }
    }
    None
}

fn detect_avx2() -> bool {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        std::arch::is_x86_feature_detected!("avx2")
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        false
    }
}

fn looks_like_laptop_gpu(name: &str) -> bool {
    let g = name.to_ascii_lowercase();
    g.contains("laptop")
        || g.contains("mobile")
        || g.contains("max-q")
        || g.contains("7600s")
        || g.contains("7600m")
        || g.contains("7700s")
        || g.contains("6800s")
        || g.contains("6700s")
}

/// Returns `(total_ram_gb, available_ram_gb, pagefile_or_swap_gb)`.
fn detect_memory_gb() -> (u64, u64, u64) {
    #[cfg(target_os = "linux")]
    {
        if let Ok(raw) = std::fs::read_to_string("/proc/meminfo") {
            let mut mem_kb = 0u64;
            let mut avail_kb = 0u64;
            let mut swap_kb = 0u64;
            for line in raw.lines() {
                if let Some(rest) = line.strip_prefix("MemTotal:") {
                    mem_kb = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
                } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
                    avail_kb = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
                } else if let Some(rest) = line.strip_prefix("SwapTotal:") {
                    swap_kb = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
                }
            }
            if mem_kb > 0 {
                let total = (mem_kb + 524_288) / 1_048_576;
                let avail = (avail_kb + 524_288) / 1_048_576;
                let swap = (swap_kb + 524_288) / 1_048_576;
                return (total.max(1), avail, swap);
            }
        }
        (16, 12, 0)
    }
    #[cfg(target_os = "windows")]
    {
        #[repr(C)]
        struct MemoryStatusEx {
            dw_length: u32,
            dw_memory_load: u32,
            ull_total_phys: u64,
            ull_avail_phys: u64,
            ull_total_page_file: u64,
            ull_avail_page_file: u64,
            ull_total_virtual: u64,
            ull_avail_virtual: u64,
            ull_avail_extended_virtual: u64,
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
        }
        let mut st = MemoryStatusEx {
            dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
            dw_memory_load: 0,
            ull_total_phys: 0,
            ull_avail_phys: 0,
            ull_total_page_file: 0,
            ull_avail_page_file: 0,
            ull_total_virtual: 0,
            ull_avail_virtual: 0,
            ull_avail_extended_virtual: 0,
        };
        if unsafe { GlobalMemoryStatusEx(&mut st) } != 0 && st.ull_total_phys > 0 {
            let gib = 1024u64 * 1024 * 1024;
            let phys = (st.ull_total_phys + gib / 2) / gib;
            let avail = (st.ull_avail_phys + gib / 2) / gib;
            // Windows reports RAM + pagefile in ullTotalPageFile; subtract physical RAM for true pagefile size.
            let pf_only = st.ull_total_page_file.saturating_sub(st.ull_total_phys);
            let pf = (pf_only + gib / 2) / gib;
            return (phys.max(1), avail, pf);
        }
        (16, 12, 0)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        (16, 12, 0)
    }
}

/// Lists the top 4 running processes using >256 MiB RAM (Port-Gellhorn live RAM advisor).
pub fn detect_top_ram_hogs() -> Vec<(String, u64)> {
    use std::collections::HashMap;
    let mut totals: HashMap<String, u64> = HashMap::new();
    #[cfg(target_os = "linux")]
    {
        if let Ok(entries) = std::fs::read_dir("/proc") {
            for e in entries.flatten() {
                let name = e.file_name();
                if !name.to_string_lossy().bytes().all(|b| b.is_ascii_digit()) {
                    continue;
                }
                let p = e.path();
                let Ok(status) = std::fs::read_to_string(p.join("status")) else { continue };
                let mut proc_name = String::new();
                let mut rss_kb = 0u64;
                for line in status.lines() {
                    if let Some(v) = line.strip_prefix("Name:") {
                        proc_name = v.trim().to_string();
                    } else if let Some(v) = line.strip_prefix("VmRSS:") {
                        rss_kb = v.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
                    }
                }
                if !proc_name.is_empty() && rss_kb > 0 {
                    *totals.entry(proc_name).or_insert(0) += rss_kb / 1024;
                }
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new("tasklist");
        cmd.args(["/FO", "CSV", "/NH"]);
        cmd.creation_flags(0x0800_0000);
        if let Ok(out) = cmd.output()
            && out.status.success()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines() {
                let cols: Vec<&str> = line.split("\",\"").collect();
                if cols.len() >= 5 {
                    let name = cols[0].trim_matches('"').trim_end_matches(".exe").to_string();
                    let mem_digits: String = cols[4].chars().filter(|c| c.is_ascii_digit()).collect();
                    if let Ok(kb) = mem_digits.parse::<u64>() {
                        *totals.entry(name).or_insert(0) += kb / 1024;
                    }
                }
            }
        }
    }
    let mut ranked: Vec<(String, u64)> = totals
        .into_iter()
        .filter(|(n, mb)| *mb >= 256 && !n.eq_ignore_ascii_case("infinite-launcher") && !n.eq_ignore_ascii_case("larp"))
        .collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1));
    ranked.truncate(4);
    ranked
}

fn detect_free_disk_gb(path: &Path) -> Option<u64> {
    let probe = if path.exists() {
        path
    } else {
        path.parent().filter(|p| p.exists()).unwrap_or_else(|| Path::new("."))
    };
    #[cfg(target_os = "linux")]
    {
        let out = Command::new("df").args(["-BG", "--output=avail"]).arg(probe).output().ok()?;
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            let val = text.lines().nth(1)?.trim().trim_end_matches('G');
            return val.parse::<u64>().ok();
        }
        None
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetDiskFreeSpaceExW(
                dir: *const u16,
                free_caller: *mut u64,
                total: *mut u64,
                total_free: *mut u64,
            ) -> i32;
        }
        let wide: Vec<u16> = probe.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let (mut free, mut total, mut total_free) = (0u64, 0u64, 0u64);
        if unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, &mut total, &mut total_free) } != 0 {
            return Some(free / (1024 * 1024 * 1024));
        }
        None
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = probe;
        None
    }
}

fn detect_gpu() -> (String, u64, String) {
    // 1. Try nvidia-smi (works on both Linux and Windows with NVIDIA drivers)
    let mut smi = Command::new("nvidia-smi");
    smi.args(["--query-gpu=name,memory.total,driver_version", "--format=csv,noheader,nounits"]);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        smi.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    if let Ok(out) = smi.output()
        && out.status.success()
    {
        let text = String::from_utf8_lossy(&out.stdout);
        if let Some(line) = text.lines().next() {
            let parts: Vec<&str> = line.split(',').map(str::trim).collect();
            if parts.len() >= 2 && !parts[0].is_empty() {
                let vram = parts[1].parse::<u64>().unwrap_or(0);
                let drv = parts.get(2).copied().unwrap_or("").to_string();
                return (parts[0].to_string(), vram, drv);
            }
        }
    }
    // 2. Windows Display Class Registry fallback (detects AMD Radeon / Intel Arc name, exact VRAM & driver!)
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let mut reg = Command::new("reg");
        reg.args([
            "query",
            r"HKLM\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}",
            "/s",
        ]);
        reg.creation_flags(0x0800_0000);
        if let Ok(out) = reg.output()
            && out.status.success()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            let mut best: Option<(String, u64, String)> = None;
            let mut cur_name = String::new();
            let mut cur_vram = 0u64;
            let mut cur_drv = String::new();
            let flush = |best: &mut Option<(String, u64, String)>, n: &str, v: u64, d: &str| {
                if !n.is_empty()
                    && !n.to_ascii_lowercase().contains("microsoft basic")
                    && best.as_ref().is_none_or(|b| v > b.1)
                {
                    *best = Some((n.to_string(), v, d.to_string()));
                }
            };
            for line in text.lines() {
                if line.starts_with("HKEY_") {
                    flush(&mut best, &cur_name, cur_vram, &cur_drv);
                    cur_name.clear();
                    cur_vram = 0;
                    cur_drv.clear();
                } else if let Some((_, rhs)) = line.split_once("DriverDesc") {
                    if let Some((_, val)) = rhs.split_once("REG_SZ") {
                        cur_name = val.trim().to_string();
                    }
                } else if let Some((_, rhs)) = line.split_once("DriverVersion") {
                    if let Some((_, val)) = rhs.split_once("REG_SZ") {
                        cur_drv = val.trim().to_string();
                    }
                } else if let Some((_, rhs)) = line.split_once("HardwareInformation.qwMemorySize") {
                    if let Some((_, val)) = rhs.split_once("REG_QWORD") {
                        if let Ok(bytes) = u64::from_str_radix(val.trim().trim_start_matches("0x"), 16) {
                            cur_vram = bytes / (1024 * 1024);
                        }
                    }
                }
            }
            flush(&mut best, &cur_name, cur_vram, &cur_drv);
            if let Some(found) = best {
                return found;
            }
        }
    }
    // 3. Linux lspci + DRM sysfs VRAM fallback (AMD/Intel on Linux)
    if cfg!(target_os = "linux") {
        let mut sysfs_vram_mb = 0u64;
        if let Ok(rd) = std::fs::read_dir("/sys/class/drm") {
            for e in rd.flatten() {
                let p = e.path().join("device/mem_info_vram_total");
                if let Ok(raw) = std::fs::read_to_string(p)
                    && let Ok(bytes) = raw.trim().parse::<u64>()
                {
                    sysfs_vram_mb = sysfs_vram_mb.max(bytes / (1024 * 1024));
                }
            }
        }
        if let Ok(out) = Command::new("lspci").output()
            && out.status.success()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines() {
                if (line.contains("VGA compatible controller") || line.contains("3D controller"))
                    && let Some((_, desc)) = line.split_once(": ")
                {
                    return (desc.trim().to_string(), sysfs_vram_mb, String::new());
                }
            }
        }
    }
    ("Discrete GPU (auto)".to_string(), 0, String::new())
}

#[derive(Debug, Clone, Copy)]
pub struct FrameSample {
    pub fps: f32,
    pub ms: f32,
}

#[derive(Debug, Default, Clone)]
pub struct TelemetryTracker {
    pub samples: VecDeque<FrameSample>,
}

impl TelemetryTracker {
    const MAX_SAMPLES: usize = 96;

    /// Parses a log line for `"NN fps"` / `"NN.N ms/frame"` patterns written by Infinite.
    pub fn ingest_line(&mut self, line: &str) {
        if let Some(sample) = parse_fps_line(line) {
            self.samples.push_back(sample);
            if self.samples.len() > Self::MAX_SAMPLES {
                self.samples.pop_front();
            }
        }
    }

    /// Loads historical FPS samples from the tail of the last `play.log` session.
    /// Reads at most the last 256 KiB so multi-megabyte logs never stall startup.
    pub fn load_from_log(&mut self, play_log: &Path) {
        use std::io::{Read, Seek, SeekFrom};
        let Ok(mut f) = std::fs::File::open(play_log) else { return };
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        const MAX_TAIL: u64 = 256 * 1024;
        if len > MAX_TAIL {
            let _ = f.seek(SeekFrom::End(-(MAX_TAIL as i64)));
        }
        let mut buf = Vec::with_capacity(len.min(MAX_TAIL) as usize);
        if f.read_to_end(&mut buf).is_ok() {
            let raw = String::from_utf8_lossy(&buf);
            for line in raw.lines() {
                self.ingest_line(line);
            }
        }
    }

    pub fn current(&self) -> Option<FrameSample> {
        self.samples.back().copied()
    }

    pub fn avg_fps(&self) -> f32 {
        if self.samples.is_empty() {
            return 0.0;
        }
        let sum: f32 = self.samples.iter().map(|s| s.fps).sum();
        sum / self.samples.len() as f32
    }

    pub fn one_percent_low(&self) -> f32 {
        if self.samples.is_empty() {
            return 0.0;
        }
        let mut vals: Vec<f32> = self.samples.iter().map(|s| s.fps).collect();
        vals.sort_by(|a, b| a.total_cmp(b));
        let idx = (vals.len() / 20).min(vals.len() - 1);
        vals[idx]
    }
}

fn parse_fps_line(line: &str) -> Option<FrameSample> {
    // Matches e.g. "60 fps 16.7 ms/frame" or "fps=59.4"
    let lower = line.to_ascii_lowercase();
    if let Some(pos) = lower.find(" fps") {
        let prefix = lower[..pos].trim_end();
        let num_str = prefix.split(|c: char| !c.is_ascii_digit() && c != '.').next_back()?;
        let fps: f32 = num_str.parse().ok()?;
        if !(1.0..=500.0).contains(&fps) {
            return None;
        }
        let ms = if let Some(mpos) = lower.find(" ms/frame") {
            let mp = lower[..mpos].trim_end();
            mp.split(|c: char| !c.is_ascii_digit() && c != '.')
                .next_back()
                .and_then(|s| s.parse::<f32>().ok())
                .unwrap_or(1000.0 / fps)
        } else {
            1000.0 / fps
        };
        return Some(FrameSample { fps, ms });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fps_telemetry_line() {
        let s = parse_fps_line("Infinite v0.6.0 | 60 fps 16.7 ms/frame 19 draws/frame").unwrap();
        assert!((s.fps - 60.0).abs() < 0.01);
        assert!((s.ms - 16.7).abs() < 0.05);
    }
}
