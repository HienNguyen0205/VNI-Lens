//! Best-effort machine monitor for the optional local model: CPU/RAM via sysinfo,
//! GPU temperature/utilization/VRAM via `nvidia-smi` when present, plus a thermal
//! pause gate with hysteresis (pause background jobs when hot, resume when cooled).

use std::time::Duration;

use serde::{Deserialize, Serialize};
use sysinfo::System;
use tokio::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SystemSample {
    pub cpu_usage_pct: Option<f64>,
    pub ram_used_mb: Option<u64>,
    pub ram_total_mb: Option<u64>,
    pub gpu_temp_c: Option<f64>,
    pub gpu_util_pct: Option<f64>,
    pub vram_used_mb: Option<u64>,
    pub vram_total_mb: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GpuSample {
    pub temp_c: f64,
    pub util_pct: f64,
    pub memory_used_mb: u64,
    pub memory_total_mb: u64,
}

/// Parse `nvidia-smi --query-gpu=temperature.gpu,utilization.gpu,memory.used,memory.total --format=csv,noheader,nounits`.
pub fn parse_nvidia_smi(output: &str) -> Option<GpuSample> {
    let line = output.lines().map(str::trim).find(|l| !l.is_empty())?;
    let parts: Vec<&str> = line.split(',').map(str::trim).collect();
    if parts.len() < 4 {
        return None;
    }
    let temp_c = parts[0].parse::<f64>().ok()?;
    let util_pct = parts[1].parse::<f64>().ok()?;
    let memory_used_mb = parts[2].parse::<f64>().ok()?;
    let memory_total_mb = parts[3].parse::<f64>().ok()?;
    if !temp_c.is_finite() || !util_pct.is_finite() || memory_total_mb < 0.0 {
        return None;
    }
    Some(GpuSample {
        temp_c,
        util_pct: util_pct.clamp(0.0, 100.0),
        memory_used_mb: memory_used_mb.max(0.0) as u64,
        memory_total_mb: memory_total_mb.max(0.0) as u64,
    })
}

/// Hysteresis gate: sets `paused` at/above `limit_c`, clears only at/below `resume_c`.
/// Missing readings leave the current state unchanged.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ThermalGate {
    pub paused: bool,
}

impl ThermalGate {
    pub fn update(&mut self, temp_c: Option<f64>, limit_c: f64, resume_c: f64) -> bool {
        if let Some(temp) = temp_c.filter(|t| t.is_finite()) {
            if !self.paused && temp >= limit_c {
                self.paused = true;
            } else if self.paused && temp <= resume_c {
                self.paused = false;
            }
        }
        self.paused
    }
}

async fn read_gpu() -> Option<GpuSample> {
    let mut cmd = Command::new("nvidia-smi");
    cmd.args([
        "--query-gpu=temperature.gpu,utilization.gpu,memory.used,memory.total",
        "--format=csv,noheader,nounits",
    ]);
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000);
    }
    let output = tokio::time::timeout(Duration::from_secs(3), cmd.output())
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_nvidia_smi(&String::from_utf8_lossy(&output.stdout))
}

/// One system sample; never fails (missing GPU/RAM fields are `None`).
pub async fn sample_system() -> SystemSample {
    let gpu = read_gpu().await;
    let mem = tokio::task::spawn_blocking(|| {
        let mut sys = match System::new() {
            Ok(sys) => sys,
            Err(_) => return (None, None, None),
        };
        sys.refresh_memory();
        sys.refresh_cpu_usage();
        let mut cpu = None;
        // A second refresh after a short pause yields a meaningful CPU utilization.
        std::thread::sleep(Duration::from_millis(150));
        sys.refresh_cpu_usage();
        let usage = sys.global_cpu_usage();
        if usage.is_finite() {
            cpu = Some((usage as f64).clamp(0.0, 100.0));
        }
        let used_mb = sys.used_memory() / (1024 * 1024);
        let total_mb = sys.total_memory() / (1024 * 1024);
        (cpu, Some(used_mb), Some(total_mb).filter(|v| *v > 0))
    })
    .await
    .ok()
    .unwrap_or((None, None, None));

    SystemSample {
        cpu_usage_pct: mem.0,
        ram_used_mb: mem.1,
        ram_total_mb: mem.2,
        gpu_temp_c: gpu.map(|g| g.temp_c),
        gpu_util_pct: gpu.map(|g| g.util_pct),
        vram_used_mb: gpu.map(|g| g.memory_used_mb),
        vram_total_mb: gpu.map(|g| g.memory_total_mb),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nvidia_smi_csv_and_rejects_garbage() {
        let gpu = parse_nvidia_smi("44, 12, 118, 4096\n").unwrap();
        assert_eq!(gpu.temp_c, 44.0);
        assert_eq!(gpu.util_pct, 12.0);
        assert_eq!(gpu.memory_used_mb, 118);
        assert_eq!(gpu.memory_total_mb, 4096);
        assert!(parse_nvidia_smi("").is_none());
        assert!(parse_nvidia_smi("N/A, 3, 1, 4096").is_none());
        assert!(parse_nvidia_smi("44, 12").is_none());
    }

    #[test]
    fn thermal_gate_hysteresis() {
        let mut gate = ThermalGate::default();
        assert!(!gate.update(Some(70.0), 85.0, 80.0));
        assert!(gate.update(Some(85.0), 85.0, 80.0));
        // Still above resume threshold keeps it paused.
        assert!(gate.update(Some(82.0), 85.0, 80.0));
        // Missing temp leaves pause state unchanged.
        assert!(gate.update(None, 85.0, 80.0));
        assert!(!gate.update(Some(80.0), 85.0, 80.0));
        assert!(!gate.update(Some(50.0), 85.0, 80.0));
    }
}
