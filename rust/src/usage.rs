//! One-shot whole-system utilization. GPU is the normal metric; CPU is selected
//! explicitly for WindowsEnv. An unavailable metric yields `Unknown`.

use std::time::Duration;

pub use crate::platform::{
    TotalUsageSampler as UtilizationSampler, UsageMetric, UsageReading as UsageSample,
};

/// Maximum accepted elapsed time for one due-time measurement.
pub const SAMPLE_BUDGET: Duration = Duration::from_millis(400);

/// Stateless Windows adapter. Each call owns its snapshots and any PDH query.
/// The budget limits what work is started and whether the result is accepted.
/// A synchronous Windows call already in progress can overrun the budget.
#[derive(Debug, Default)]
pub struct SystemUtilizationSampler;

impl UtilizationSampler for SystemUtilizationSampler {
    fn sample(&mut self, metric: UsageMetric, budget: Duration) -> UsageSample {
        sample_system(metric, budget.min(SAMPLE_BUDGET))
    }
}

#[cfg(not(windows))]
fn sample_system(_: UsageMetric, _: Duration) -> UsageSample {
    UsageSample::Unknown
}

#[cfg(windows)]
use native::sample_system;

#[cfg(windows)]
mod native {
    use super::{UsageMetric, UsageSample};
    use crate::usage_probe::{CpuTimes, busiest_gpu_engine_percent, cpu_busy_percent};
    use std::{
        thread,
        time::{Duration, Instant},
    };
    use windows::{
        Win32::{
            Foundation::FILETIME,
            System::{
                Performance::{
                    PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT, PDH_FMT_COUNTERVALUE,
                    PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA, PdhAddCounterW,
                    PdhCloseQuery, PdhCollectQueryData, PdhExpandWildCardPathW,
                    PdhGetFormattedCounterValue, PdhOpenQueryW,
                },
                Threading::{GetActiveProcessorGroupCount, GetSystemTimes},
            },
        },
        core::{PCWSTR, PWSTR, w},
    };

    const CPU_WINDOW: Duration = Duration::from_millis(200);
    const GPU_WINDOW: Duration = Duration::from_millis(100);
    const MAX_PATH_UNITS: u32 = 65_536;
    const MAX_COUNTERS: usize = 256;
    // The generated bindings omit this pdh.h flag. Keep contradictory
    // readings visible to the shared aggregation's range check.
    const PDH_FMT_NOCAP100: u32 = 0x0000_8000;

    pub(super) fn sample_system(metric: UsageMetric, budget: Duration) -> UsageSample {
        if budget.is_zero() {
            return UsageSample::Unknown;
        }
        let deadline = Instant::now() + budget;
        let reading = match metric {
            UsageMetric::CpuTotal => cpu(deadline, (budget / 2).min(CPU_WINDOW)),
            UsageMetric::GpuTotal => gpu(deadline),
        };
        // Include native query cleanup in the result's budget.
        if Instant::now() <= deadline {
            reading.unwrap_or(UsageSample::Unknown)
        } else {
            UsageSample::Unknown
        }
    }

    fn cpu(deadline: Instant, window: Duration) -> Option<UsageSample> {
        // SAFETY: read-only system query with no arguments.
        if unsafe { GetActiveProcessorGroupCount() } != 1 || Instant::now() >= deadline {
            // GetSystemTimes only covers the calling processor group on
            // multi-group machines. A partial reading cannot gate whole CPU.
            return None;
        }
        let before = cpu_times()?;
        wait_between_snapshots(deadline, window)?;
        Some(cpu_busy_percent(before, cpu_times()?))
    }

    fn cpu_times() -> Option<CpuTimes> {
        fn ticks(time: FILETIME) -> u64 {
            (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
        }
        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        // SAFETY: each out pointer refers to a separate initialized FILETIME.
        unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
        Some(CpuTimes {
            idle: ticks(idle),
            kernel: ticks(kernel),
            user: ticks(user),
        })
    }

    fn wait_between_snapshots(deadline: Instant, window: Duration) -> Option<()> {
        if window.is_zero() || deadline.saturating_duration_since(Instant::now()) <= window {
            return None;
        }
        thread::sleep(window);
        (Instant::now() < deadline).then_some(())
    }

    struct Query(PDH_HQUERY);

    impl Query {
        fn open() -> Option<Self> {
            let mut handle = PDH_HQUERY::default();
            // SAFETY: null selects local real-time data and handle is valid out storage.
            if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut handle) } != 0 {
                return None;
            }
            Some(Self(handle))
        }

        fn collect(&self) -> Option<()> {
            // SAFETY: the query is open for the duration of this call.
            (unsafe { PdhCollectQueryData(self.0) } == 0).then_some(())
        }
    }

    struct CounterPath {
        wide: Vec<u16>,
        name: String,
    }

    impl Drop for Query {
        fn drop(&mut self) {
            // SAFETY: this query exclusively owns the handle and its counters.
            unsafe { PdhCloseQuery(self.0) };
        }
    }

    /// Local PDH GPU Engine instances represent all observed processes and
    /// adapters. Reuse T011's sum per LUID/physical adapter/engine and take the
    /// busiest engine across adapters. The short rate window is provisional.
    fn gpu(deadline: Instant) -> Option<UsageSample> {
        let paths = gpu_paths(deadline)?;
        if deadline.saturating_duration_since(Instant::now()) <= GPU_WINDOW {
            return None;
        }
        let query = Query::open()?;
        let mut counters = Vec::with_capacity(paths.len());
        for path in &paths {
            if deadline.saturating_duration_since(Instant::now()) <= GPU_WINDOW {
                return None;
            }
            let mut counter = PDH_HCOUNTER::default();
            // SAFETY: path is NUL terminated and query owns the new counter.
            if unsafe { PdhAddCounterW(query.0, PCWSTR(path.wide.as_ptr()), 0, &mut counter) } != 0
            {
                return None;
            }
            counters.push(counter);
        }
        if deadline.saturating_duration_since(Instant::now()) <= GPU_WINDOW {
            return None;
        }
        query.collect()?;
        wait_between_snapshots(deadline, GPU_WINDOW)?;
        query.collect()?;
        let mut readings = Vec::with_capacity(counters.len());
        for (path, counter) in paths.iter().zip(counters) {
            if Instant::now() >= deadline {
                return None;
            }
            let mut value = PDH_FMT_COUNTERVALUE::default();
            // SAFETY: counter belongs to the live query; value is valid out storage.
            let status = unsafe {
                PdhGetFormattedCounterValue(
                    counter,
                    PDH_FMT(PDH_FMT_DOUBLE.0 | PDH_FMT_NOCAP100),
                    None,
                    &mut value,
                )
            };
            if status != 0
                || ![PDH_CSTATUS_VALID_DATA, PDH_CSTATUS_NEW_DATA].contains(&value.CStatus)
            {
                return None;
            }
            // SAFETY: a successful call with PDH_FMT_DOUBLE populated doubleValue.
            readings.push((path.name.as_str(), unsafe { value.Anonymous.doubleValue }));
        }
        Some(busiest_gpu_engine_percent(&readings))
    }

    fn gpu_paths(deadline: Instant) -> Option<Vec<CounterPath>> {
        let wildcard = w!("\\GPU Engine(*)\\Utilization Percentage");
        let mut chars = 0;
        if deadline.saturating_duration_since(Instant::now()) <= GPU_WINDOW {
            return None;
        }
        // SAFETY: no buffer on the sizing call; chars is valid out storage.
        let status =
            unsafe { PdhExpandWildCardPathW(PCWSTR::null(), wildcard, None, &mut chars, 0) };
        if status != PDH_MORE_DATA
            || !(2..=MAX_PATH_UNITS).contains(&chars)
            || deadline.saturating_duration_since(Instant::now()) <= GPU_WINDOW
        {
            return None;
        }
        let mut buffer = vec![0_u16; chars as usize];
        // SAFETY: buffer has the declared capacity in UTF-16 units.
        let status = unsafe {
            PdhExpandWildCardPathW(
                PCWSTR::null(),
                wildcard,
                Some(PWSTR(buffer.as_mut_ptr())),
                &mut chars,
                0,
            )
        };
        if status != 0 || deadline.saturating_duration_since(Instant::now()) <= GPU_WINDOW {
            return None;
        }
        // MULTI_SZ ends with an empty string after the last terminated path.
        let paths = buffer.get(..chars as usize)?.strip_suffix(&[0, 0])?;
        let mut result = Vec::new();
        for path in paths.split(|unit| *unit == 0) {
            if path.is_empty() || result.len() == MAX_COUNTERS {
                return None;
            }
            let name = String::from_utf16(path).ok()?;
            let mut wide = path.to_vec();
            wide.push(0);
            result.push(CounterPath { wide, name });
        }
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_sampler_rejects_zero_budget_for_both_metrics() {
        let mut sampler = SystemUtilizationSampler;
        for metric in [UsageMetric::CpuTotal, UsageMetric::GpuTotal] {
            assert_eq!(sampler.sample(metric, Duration::ZERO), UsageSample::Unknown);
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn system_sampler_reports_unavailable_metrics_on_non_windows() {
        let mut sampler = SystemUtilizationSampler;
        for metric in [UsageMetric::CpuTotal, UsageMetric::GpuTotal] {
            assert_eq!(sampler.sample(metric, SAMPLE_BUDGET), UsageSample::Unknown);
        }
    }
}
