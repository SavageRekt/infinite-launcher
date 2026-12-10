use std::collections::VecDeque;
use std::path::Path;
use std::process::Command;

use crate::config::{AppConfig, PerfPreset};

#[derive(Debug, Clone)]
pub struct HardwareInfo {
    pub cpu_name: String,
    pub cpu_threads: usize,
    pub ram_gb: u64,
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
            gpu_name: "Detecting GPU...".to_string(),
            vram_mb: 0,
        }
    }

    pub fn detect() -> Self {
        let cpu_threads = std::thread::available_parallelism().map_or(8, |n| n.get());
        let cpu_name = detect_cpu_name().unwrap_or_else(|| format!("{cpu_threads}-thread CPU"));
        let ram_gb = detect_ram_gb().unwrap_or(16);
        let (gpu_name, vram_mb) = detect_gpu();
        Self { cpu_name, cpu_threads, ram_gb, gpu_name, vram_mb }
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

    /// Applies optimal Infinite v0.6.0 settings tailored to this machine's detected GPU & RAM.
    pub fn apply_auto_tune(&self, cfg: &mut AppConfig) -> String {
        let tier = self.readiness();
        cfg.apply_preset(tier.preset());
        let g = self.gpu_name.to_ascii_lowercase();
        if g.contains("nvidia") || g.contains("rtx") || g.contains("geforce") {
            cfg.upscaler = "dlss".into();
        } else if g.contains("radeon") || g.contains("amd") {
            cfg.upscaler = "fsr".into();
        } else {
            cfg.upscaler = "auto".into();
        }
        // Enable VRAM pre-warming if system has >= 24 GB RAM
        cfg.heap_ahead = self.ram_gb >= 24;
        cfg.descriptor_stripes = if self.cpu_threads >= 12 { 1 } else { 0 };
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
    } else if let Ok(id) = std::env::var("PROCESSOR_IDENTIFIER")
        && !id.trim().is_empty()
    {
        return Some(id.trim().to_string());
    }
    None
}

fn detect_ram_gb() -> Option<u64> {
    if cfg!(target_os = "linux") {
        let raw = std::fs::read_to_string("/proc/meminfo").ok()?;
        for line in raw.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
                return Some((kb + 524_288) / 1_048_576);
            }
        }
    }
    None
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
