use std::collections::VecDeque;
use std::path::Path;
use std::process::Command;

use crate::config::{AppConfig, PerfPreset};

#[derive(Debug, Clone)]
pub struct HardwareInfo {
    pub cpu_name: String,
    pub cpu_threads: usize,
    pub ram_gb: u64,
    pub pagefile_total_gb: u64,
    pub disk_free_gb: Option<u64>,
    pub gpu_name: String,
    pub vram_mb: u64,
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
            ram_gb: 16,
            pagefile_total_gb: 0,
            disk_free_gb: None,
            gpu_name: "Detecting GPU...".to_string(),
            vram_mb: 0,
        }
    }

    pub fn detect(install_dir: &Path) -> Self {
        let cpu_threads = std::thread::available_parallelism().map_or(8, |n| n.get());
        let cpu_name = detect_cpu_name().unwrap_or_else(|| format!("{cpu_threads}-thread CPU"));
        let (ram_gb, pagefile_total_gb) = detect_memory_gb();
        let disk_free_gb = detect_free_disk_gb(install_dir);
        let (gpu_name, vram_mb) = detect_gpu();
        Self { cpu_name, cpu_threads, ram_gb, pagefile_total_gb, disk_free_gb, gpu_name, vram_mb }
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

    /// Applies optimal Infinite v1.0.0 settings tailored to this machine's detected GPU, CPU & RAM.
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
        cfg.heap_ahead = self.ram_gb >= 24;
        cfg.descriptor_stripes = if self.cpu_threads >= 12 { 1 } else { 0 };
        cfg.defer_lists = if self.cpu_threads >= 12 { "on".into() } else { "auto".into() };
        cfg.async_compute = true;
        cfg.submit_ahead = if self.cpu_threads >= 8 { "on".into() } else { "off".into() };
        cfg.hybrid_mem = "auto".into();
        cfg.async_alloc_reset = true;
        cfg.driver_bg_low = self.cpu_threads >= 12;
        if self.vram_mb > 0 && self.vram_mb <= 8_500 {
            cfg.stream_budget = "2500".into();
        } else {
            cfg.stream_budget = "default".into();
        }
        format!(
            "Auto-tuned for {} ({} GB RAM, {} threads) -> {}",
            self.gpu_name,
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

fn detect_memory_gb() -> (u64, u64) {
    #[cfg(target_os = "linux")]
    {
        if let Ok(raw) = std::fs::read_to_string("/proc/meminfo") {
            let mut mem_kb = 0u64;
            let mut swap_kb = 0u64;
            for line in raw.lines() {
                if let Some(rest) = line.strip_prefix("MemTotal:") {
                    mem_kb = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
                } else if let Some(rest) = line.strip_prefix("SwapTotal:") {
                    swap_kb = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
                }
            }
            if mem_kb > 0 {
                return ((mem_kb + 524_288) / 1_048_576, (mem_kb + swap_kb + 524_288) / 1_048_576);
            }
        }
        (16, 16)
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
            let pf = (st.ull_total_page_file + gib / 2) / gib;
            return (phys.max(1), pf.max(phys));
        }
        (16, 16)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        (16, 16)
    }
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

fn detect_gpu() -> (String, u64) {
    // 1. Try nvidia-smi (works on both Linux and Windows with NVIDIA drivers)
    let mut smi = Command::new("nvidia-smi");
    smi.args(["--query-gpu=name,memory.total", "--format=csv,noheader,nounits"]);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        smi.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    if let Ok(out) = smi.output()
        && out.status.success()
    {
        let text = String::from_utf8_lossy(&out.stdout);
        if let Some(line) = text.lines().next()
            && let Some((name, mem)) = line.split_once(',')
        {
            let vram = mem.trim().parse::<u64>().unwrap_or(0);
            let clean = name.trim().to_string();
            if !clean.is_empty() {
                return (clean, vram);
            }
        }
    }
    // 2. Linux lspci fallback
    if cfg!(target_os = "linux")
        && let Ok(out) = Command::new("lspci").output()
        && out.status.success()
    {
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            if (line.contains("VGA compatible controller") || line.contains("3D controller"))
                && let Some((_, desc)) = line.split_once(": ")
            {
                return (desc.trim().to_string(), 0);
            }
        }
    }
    ("Discrete GPU (auto)".to_string(), 0)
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
