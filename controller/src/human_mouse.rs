use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::Mutex,
};

use anyhow::{anyhow, Result};
use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MousePoint {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct TrajectoryRequest {
    pub start: MousePoint,
    pub end: MousePoint,
    pub num_points: Option<usize>,
    pub jitter_amplitude: Option<f64>,
    pub speed_factor: Option<f64>,
    pub seed: Option<u64>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct TrajectoryResponse {
    pub points: Vec<MousePoint>,
    pub duration_ms: f64,
}

static PYTHON_PROCESS: Lazy<Mutex<Option<std::process::Child>>> = Lazy::new(|| Mutex::new(None));

fn find_bridge_script() -> Result<PathBuf> {
    let mut search_roots = Vec::new();

    if let Ok(executable_path) = std::env::current_exe() {
        if let Some(executable_dir) = executable_path.parent() {
            search_roots.extend(executable_dir.ancestors().map(PathBuf::from));
        }
    }

    if let Ok(current_dir) = std::env::current_dir() {
        search_roots.extend(current_dir.ancestors().map(PathBuf::from));
    }

    for root in search_roots {
        let candidate = root.join("human_mouse_bridge.py");
        if candidate.is_file() {
            return Ok(candidate);
        }
    }

    Err(anyhow!("unable to locate human_mouse_bridge.py"))
}

fn python_executable() -> PathBuf {
    PathBuf::from("uv")
}

pub struct HumanMouseController;

impl HumanMouseController {
    pub fn new() -> Result<Self> {
        let python_script_path = find_bridge_script()?;

        let child = Command::new(python_executable())
            .args(["run", "python"])
            .arg(python_script_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;

        *PYTHON_PROCESS.lock().unwrap() = Some(child);

        Ok(Self)
    }

    pub fn generate_trajectory(&self, request: &TrajectoryRequest) -> Result<TrajectoryResponse> {
        let mut process_guard = PYTHON_PROCESS.lock().unwrap();
        let child = process_guard.as_mut().ok_or_else(|| anyhow::anyhow!("Python process not started"))?;

        let stdin = child.stdin.as_mut().ok_or_else(|| anyhow::anyhow!("No stdin"))?;
        let stdout = child.stdout.as_mut().ok_or_else(|| anyhow::anyhow!("No stdout"))?;

        // Send request
        let request_json = serde_json::to_string(request)?;
        writeln!(stdin, "{}", request_json)?;

        // Read response
        let mut reader = BufReader::new(stdout);
        let mut response_line = String::new();
        reader.read_line(&mut response_line)?;

        let response: TrajectoryResponse = serde_json::from_str(response_line.trim())?;
        Ok(response)
    }
}

impl Default for HumanMouseController {
    fn default() -> Self {
        Self::new().unwrap_or(Self)
    }
}

impl Drop for HumanMouseController {
    fn drop(&mut self) {
        if let Ok(mut guard) = PYTHON_PROCESS.lock() {
            if let Some(mut child) = guard.take() {
                let _ = child.kill();
            }
        }
    }
}