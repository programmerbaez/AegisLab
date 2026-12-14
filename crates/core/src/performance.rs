use serde::{Deserialize, Serialize};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use sysinfo::{Pid, ProcessesToUpdate, System};
use tokio::{sync::Semaphore, task::JoinHandle, time};
use uuid::Uuid;

const MAX_DURATION: u64 = 60;
const MAX_CONCURRENCY: usize = 2;
const MAX_RPS: u32 = 10;
const MAX_REQUESTS: u32 = 300;
const SAMPLE_LIMIT: usize = 120;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PerformanceConfig {
    pub duration_secs: u64,
    pub concurrency: usize,
    pub requests_per_second: u32,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Resources {
    pub cpu_percent: Option<f32>,
    pub memory_bytes: Option<u64>,
    pub process_count: Option<usize>,
    pub thread_count: Option<usize>,
    pub disk_bytes: Option<u64>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    pub elapsed_ms: u64,
    pub requests: u64,
    pub cpu_percent: Option<f32>,
    pub memory_used_mb: Option<f64>,
    pub processes: Option<usize>,
    pub threads: Option<usize>,
    pub disk_read_bytes: Option<u64>,
    pub disk_written_bytes: Option<u64>,
    pub requests_per_second: f64,
    pub error_rate: f64,
    pub p50_ms: Option<f64>,
    pub p95_ms: Option<f64>,
    pub p99_ms: Option<f64>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerformanceResult {
    pub id: String,
    pub app_version: String,
    pub profile: String,
    pub duration_ms: u64,
    pub requests: u64,
    pub errors: u64,
    pub startup_ms: Option<u64>,
    pub baseline: PerformanceBaseline,
    pub peak: Sample,
    pub leak_trend_mb_per_minute: String,
    pub leak_evidence: String,
    pub recovered: Option<bool>,
    pub stop_reason: String,
    pub series: Vec<Sample>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerformanceBaseline {
    pub cpu_percent: Option<f32>,
    pub memory_used_mb: Option<f64>,
    pub total_memory_mb: Option<f64>,
    pub processes: Option<usize>,
    pub threads: Option<usize>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerformanceSnapshot {
    pub running: bool,
    pub profile: Option<String>,
    pub baseline: Option<Resources>,
    pub sample: Option<Sample>,
    pub series: Vec<Sample>,
    pub result: Option<PerformanceResult>,
}
struct State {
    running: bool,
    profile: Option<String>,
    baseline: Option<Resources>,
    sample: Option<Sample>,
    result: Option<PerformanceResult>,
    series: Vec<Sample>,
    history: Vec<PerformanceResult>,
    task: Option<JoinHandle<()>>,
    started: Option<Instant>,
    errors: u64,
}
#[derive(Clone)]
pub struct PerformanceEngine(Arc<Mutex<State>>);
impl Default for PerformanceEngine {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(State {
            running: false,
            profile: None,
            baseline: None,
            sample: None,
            result: None,
            series: Vec::new(),
            history: Vec::new(),
            task: None,
            started: None,
            errors: 0,
        })))
    }
}
impl PerformanceEngine {
    pub fn start(&self, profile: String, custom: Option<PerformanceConfig>) -> Result<(), String> {
        let config = config(&profile, custom)?;
        let mut s = self.0.lock().map_err(|_| "Estado no disponible")?;
        if s.running {
            return Err("Ya hay una prueba activa".into());
        }
        s.running = true;
        s.profile = Some(profile.clone());
        let base = resources();
        s.baseline = Some(base.clone());
        s.started = Some(Instant::now());
        s.errors = 0;
        s.sample = None;
        s.series.clear();
        s.result = None;
        let state = self.0.clone();
        s.task = Some(tokio::spawn(async move {
            run(state, profile, config).await;
        }));
        Ok(())
    }
    pub fn stop(&self) {
        if let Ok(mut s) = self.0.lock() {
            if !s.running {
                return;
            }
            if let Some(t) = s.task.take() {
                t.abort();
            }
            let profile = s.profile.clone().unwrap_or_else(|| "basic".into());
            let baseline = s
                .baseline
                .clone()
                .map(|r| baseline(&r))
                .unwrap_or_else(|| baseline(&resources()));
            let series = s.series.clone();
            let sample = maximum_sample(&series);
            let requests = s.sample.as_ref().map_or(0, |x| x.requests);
            let errors = s.errors;
            let duration = s.started.map_or(0, |at| at.elapsed().as_millis() as u64);
            let result = build_result(
                profile,
                baseline,
                series,
                sample,
                ResultSummary {
                    reason: "stopped by user".into(),
                    requests,
                    errors,
                    duration_ms: duration,
                },
            );
            s.result = Some(result.clone());
            s.history.push(result);
            s.history.truncate(20);
            s.running = false;
        }
    }
    pub fn snapshot(&self) -> PerformanceSnapshot {
        let s = self.0.lock().unwrap();
        PerformanceSnapshot {
            running: s.running,
            profile: s.profile.clone(),
            baseline: s.baseline.clone(),
            sample: s.sample.clone(),
            series: s.series.clone(),
            result: s.result.clone(),
        }
    }
    pub fn history(&self) -> Vec<PerformanceResult> {
        self.0.lock().unwrap().history.clone()
    }
}
fn config(profile: &str, custom: Option<PerformanceConfig>) -> Result<PerformanceConfig, String> {
    let defaults = match profile {
        "basic" => PerformanceConfig {
            duration_secs: 5,
            concurrency: 1,
            requests_per_second: 1,
        },
        "ramp" => return Err("Perfil ramp no implementado; seleccione basic o custom".into()),
        "concurrency" => PerformanceConfig {
            duration_secs: 10,
            concurrency: 2,
            requests_per_second: 2,
        },
        "stability" => PerformanceConfig {
            duration_secs: 30,
            concurrency: 1,
            requests_per_second: 1,
        },
        "recovery" => {
            return Err("Perfil recovery no implementado: no se simula recuperación".into())
        }
        "custom" => custom.ok_or("Perfil personalizado requiere configuración")?,
        _ => return Err("Perfil desconocido".into()),
    };
    if defaults.duration_secs == 0
        || defaults.duration_secs > MAX_DURATION
        || defaults.concurrency == 0
        || defaults.concurrency > MAX_CONCURRENCY
        || defaults.requests_per_second == 0
        || defaults.requests_per_second > MAX_RPS
    {
        return Err("Configuración fuera de límites".into());
    }
    if profile == "custom" && defaults.duration_secs > 30 {
        return Err("Configuración personalizada limitada a 30 segundos".into());
    }
    Ok(defaults)
}
fn resources() -> Resources {
    let mut sys = match System::new() {
        Ok(s) => s,
        Err(_) => {
            return Resources {
                cpu_percent: None,
                memory_bytes: None,
                process_count: None,
                thread_count: None,
                disk_bytes: None,
            }
        }
    };
    sys.refresh_processes(
        ProcessesToUpdate::Some(&[Pid::from_u32(std::process::id())]),
        true,
    );
    let p = sys.process(Pid::from_u32(std::process::id()));
    Resources {
        cpu_percent: p.map(|x| x.cpu_usage()),
        memory_bytes: p.map(|x| x.memory()),
        process_count: None,
        thread_count: None,
        disk_bytes: None,
    }
}
fn baseline(r: &Resources) -> PerformanceBaseline {
    PerformanceBaseline {
        cpu_percent: r.cpu_percent,
        memory_used_mb: r.memory_bytes.map(|v| v as f64 / 1_048_576.),
        total_memory_mb: None,
        processes: r.process_count,
        threads: r.thread_count,
    }
}
fn empty_sample() -> Sample {
    Sample {
        elapsed_ms: 0,
        requests: 0,
        cpu_percent: None,
        memory_used_mb: None,
        processes: None,
        threads: None,
        disk_read_bytes: None,
        disk_written_bytes: None,
        requests_per_second: 0.,
        error_rate: 0.,
        p50_ms: None,
        p95_ms: None,
        p99_ms: None,
    }
}
fn percentile(v: &mut [f64], p: f64) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    Some(v[((v.len() - 1) as f64 * p).ceil() as usize])
}
async fn collect_task(
    tasks: &mut tokio::task::JoinSet<f64>,
    values: &mut Vec<f64>,
    errors: &mut u64,
) {
    match tasks.join_next().await {
        Some(Ok(ms)) => {
            if values.len() < MAX_REQUESTS as usize {
                values.push(ms)
            }
        }
        Some(Err(_)) => *errors += 1,
        None => {}
    }
}
fn collect_ready(tasks: &mut tokio::task::JoinSet<f64>, values: &mut Vec<f64>, errors: &mut u64) {
    while let Some(result) = tasks.try_join_next() {
        match result {
            Ok(ms) => {
                if values.len() < MAX_REQUESTS as usize {
                    values.push(ms)
                }
            }
            Err(_) => *errors += 1,
        }
    }
}
fn allowed_interval(rps: u32) -> Duration {
    Duration::from_secs_f64(1.0 / f64::from(rps))
}
async fn run(state: Arc<Mutex<State>>, profile: String, c: PerformanceConfig) {
    let started = Instant::now();
    let baseline_resource = state
        .lock()
        .ok()
        .and_then(|s| s.baseline.clone())
        .unwrap_or_else(resources);
    let Ok(mut sys) = System::new() else {
        return;
    };
    let pid = Pid::from_u32(std::process::id());
    let gate = Arc::new(Semaphore::new(c.concurrency));
    let mut latencies = Vec::new();
    let mut requests = 0u64;
    let mut errors = 0u64;
    let mut tick = time::interval(Duration::from_millis(10));
    let mut last_resource_sample = Instant::now() - Duration::from_millis(200);
    let mut tasks = tokio::task::JoinSet::new();
    let mut last_launch = Instant::now();
    while started.elapsed() < Duration::from_secs(c.duration_secs)
        && requests < u64::from(MAX_REQUESTS)
    {
        let _ = profile;
        tick.tick().await;
        while tasks.len() >= c.concurrency {
            collect_task(&mut tasks, &mut latencies, &mut errors).await;
        }
        if Instant::now().saturating_duration_since(last_launch)
            < allowed_interval(c.requests_per_second)
        {
            continue;
        }
        last_launch = Instant::now();
        let permit = gate.clone().acquire_owned().await;
        let begin = Instant::now();
        tasks.spawn(async move {
            if let Ok(_permit) = permit {
                let mut checksum = 0u64;
                for i in 0..4_096u64 {
                    checksum = checksum.wrapping_add(i.wrapping_mul(i));
                }
                std::hint::black_box(checksum);
            }
            begin.elapsed().as_secs_f64() * 1000.0
        });
        requests += 1;
        collect_ready(&mut tasks, &mut latencies, &mut errors);
        let mut r = Resources {
            cpu_percent: None,
            memory_bytes: None,
            process_count: None,
            thread_count: None,
            disk_bytes: None,
        };
        if last_resource_sample.elapsed() >= Duration::from_millis(200) {
            sys.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
            last_resource_sample = Instant::now();
        }
        if let Some(process) = sys.process(pid) {
            r.cpu_percent = Some(process.cpu_usage());
            r.memory_bytes = Some(process.memory());
        }
        let elapsed = started.elapsed().as_millis() as u64;
        let sm = Sample {
            elapsed_ms: elapsed,
            requests,
            cpu_percent: r.cpu_percent,
            memory_used_mb: r.memory_bytes.map(|v| v as f64 / 1_048_576.),
            processes: None,
            threads: None,
            disk_read_bytes: None,
            disk_written_bytes: None,
            requests_per_second: requests as f64 / started.elapsed().as_secs_f64().max(0.001),
            error_rate: errors as f64 / requests as f64,
            p50_ms: percentile(&mut latencies.clone(), 0.50),
            p95_ms: percentile(&mut latencies.clone(), 0.95),
            p99_ms: percentile(&mut latencies.clone(), 0.99),
        };
        if let Ok(mut s) = state.lock() {
            s.sample = Some(sm.clone());
            if s.series.len() < SAMPLE_LIMIT {
                s.series.push(sm);
            }
            s.errors = errors;
        }
    }
    while !tasks.is_empty() {
        collect_task(&mut tasks, &mut latencies, &mut errors).await;
    }
    let duration = started.elapsed();
    let series = state.lock().map(|s| s.series.clone()).unwrap_or_default();
    let latest = maximum_sample(&series);
    let reached_cap = requests >= u64::from(MAX_REQUESTS);
    let result = build_result(
        profile,
        baseline(&baseline_resource),
        series,
        latest,
        ResultSummary {
            reason: if reached_cap {
                "request limit reached before duration".into()
            } else {
                "duration completed".into()
            },
            requests,
            errors,
            duration_ms: duration.as_millis() as u64,
        },
    );
    if let Ok(mut s) = state.lock() {
        s.running = false;
        s.result = Some(result.clone());
        s.history.push(result);
        s.history.truncate(20);
        s.task = None;
    }
}
struct ResultSummary {
    reason: String,
    requests: u64,
    errors: u64,
    duration_ms: u64,
}
fn build_result(
    profile: String,
    baseline_val: PerformanceBaseline,
    series: Vec<Sample>,
    peak: Sample,
    summary: ResultSummary,
) -> PerformanceResult {
    PerformanceResult {
        id: Uuid::new_v4().to_string(),
        app_version: env!("CARGO_PKG_VERSION").into(),
        profile,
        duration_ms: summary.duration_ms,
        requests: summary.requests,
        errors: summary.errors,
        startup_ms: None,
        baseline: baseline_val,
        peak,
        leak_trend_mb_per_minute: "not measured".into(),
        leak_evidence: "No longitudinal evidence collected".into(),
        recovered: None,
        stop_reason: summary.reason,
        series,
    }
}
fn maximum_sample(series: &[Sample]) -> Sample {
    series
        .iter()
        .max_by(|a, b| {
            a.memory_used_mb
                .unwrap_or(0.)
                .total_cmp(&b.memory_used_mb.unwrap_or(0.))
                .then_with(|| a.elapsed_ms.cmp(&b.elapsed_ms))
        })
        .cloned()
        .unwrap_or_else(empty_sample)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profiles_are_bounded() {
        assert!(config(
            "custom",
            Some(PerformanceConfig {
                duration_secs: 31,
                concurrency: 1,
                requests_per_second: 1
            })
        )
        .is_err());
        assert!(config("basic", None).is_ok());
        assert!(config("external", None).is_err());
    }
    #[test]
    fn percentile_calculation() {
        assert_eq!(percentile(&mut [4., 1., 3., 2.], 0.5), Some(3.));
    }
    #[test]
    fn configured_rate_boundaries_match_schedule() {
        assert_eq!(allowed_interval(1), Duration::from_secs(1));
        assert_eq!(allowed_interval(MAX_RPS), Duration::from_millis(100));
    }
    #[test]
    fn unsupported_recovery_and_peak_are_honest() {
        assert!(config("recovery", None).is_err());
        let mut a = empty_sample();
        a.memory_used_mb = Some(4.);
        let mut b = empty_sample();
        b.memory_used_mb = Some(9.);
        assert_eq!(maximum_sample(&[a, b]).memory_used_mb, Some(9.));
    }
}
