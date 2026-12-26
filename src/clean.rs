//! Движок очистки оперативной памяти, телеметрия до/после и история сессии.

use std::time::{Duration, Instant};

use crate::config::{Settings, StandbyMode};
use crate::sys::{
    self, MEMORY_EMPTY_WORKING_SETS, MEMORY_FLUSH_MODIFIED_LIST,
    MEMORY_PURGE_LOW_PRIORITY_STANDBY_LIST, MEMORY_PURGE_STANDBY_LIST, MemoryStatus, PerfInfo,
};

#[derive(Clone, Debug)]
pub enum StepStatus {
    Done(String),
    Skipped(String),
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct StepResult {
    pub title: &'static str,
    pub status: StepStatus,
}

#[derive(Clone, Debug)]
pub struct CleanReport {
    pub before: MemoryStatus,
    pub after: MemoryStatus,
    pub perf_before: Option<PerfInfo>,
    pub perf_after: Option<PerfInfo>,
    pub steps: Vec<StepResult>,
    pub elapsed: Duration,
    pub standby_mode: StandbyMode,
}

impl CleanReport {
    /// Насколько вырос объём доступной физической памяти (со знаком).
    pub fn freed_bytes(&self) -> i64 {
        self.after.avail_phys as i64 - self.before.avail_phys as i64
    }

    /// Насколько уменьшился системный кэш (положительное число = кэш уменьшился).
    pub fn cache_freed_bytes(&self) -> Option<i64> {
        match (self.perf_before, self.perf_after) {
            (Some(b), Some(a)) => Some(b.system_cache as i64 - a.system_cache as i64),
            _ => None,
        }
    }

    pub fn has_skipped(&self) -> bool {
        self.steps
            .iter()
            .any(|s| matches!(s.status, StepStatus::Skipped(_)))
    }
}

/// Запись об одной очистке в истории текущей сессии.
#[derive(Clone, Debug)]
pub struct HistoryEntry {
    pub run_number: usize,
    pub freed_bytes: i64,
    pub before_load: u32,
    pub after_load: u32,
    pub elapsed: Duration,
    pub summary: String,
}

/// Выполняет выбранные шаги очистки в оптимальном порядке и возвращает отчёт.
pub fn perform_cleanup(settings: &Settings, elevated: bool) -> CleanReport {
    let start = Instant::now();
    let before = sys::memory_status().unwrap_or_default();
    let perf_before = sys::performance_info();

    // Привилегии активируются только в повышенном токене (администратор).
    let _ = sys::enable_privilege("SeIncreaseQuotaPrivilege");
    let _ = sys::enable_privilege("SeProfileSingleProcessPrivilege");
    let _ = sys::enable_privilege("SeDebugPrivilege");

    let mut steps = Vec::new();

    // Шаг 1. Кэш системных файлов. Выполняем до очистки standby, чтобы
    // вытесненные страницы тоже попали под очистку.
    if settings.clear_file_cache {
        let status = if !elevated {
            StepStatus::Skipped("нужны права администратора".to_string())
        } else {
            match sys::clear_system_file_cache() {
                Ok(()) => StepStatus::Done("кэш системных файлов минимизирован".to_string()),
                Err(code) => StepStatus::Failed(sys::win32_error_text(code)),
            }
        };
        steps.push(StepResult {
            title: "Кэш системных файлов",
            status,
        });
    }

    // Шаг 2. Сброс modified list на диск (опционально, по умолчанию выключен).
    if settings.flush_modified_list {
        let status = if !elevated {
            StepStatus::Skipped("нужны права администратора".to_string())
        } else {
            match sys::memory_list_command(MEMORY_FLUSH_MODIFIED_LIST) {
                Ok(()) => StepStatus::Done("изменённые страницы (modified list) сброшены".to_string()),
                Err(nt) => StepStatus::Failed(sys::ntstatus_text(nt)),
            }
        };
        steps.push(StepResult {
            title: "Список изменённых страниц",
            status,
        });
    }

    // Шаг 3. Рабочие наборы процессов (быстрый режим ядра или поштучный с исключениями).
    if settings.trim_working_sets {
        let status = if settings.use_kernel_trim {
            if !elevated {
                StepStatus::Skipped("режим ядра требует прав администратора".to_string())
            } else {
                match sys::memory_list_command(MEMORY_EMPTY_WORKING_SETS) {
                    Ok(()) => {
                        StepStatus::Done("рабочие наборы очищены командой ядра".to_string())
                    }
                    Err(nt) => StepStatus::Failed(sys::ntstatus_text(nt)),
                }
            }
        } else {
            trim_working_sets_per_process(settings)
        };
        steps.push(StepResult {
            title: "Рабочие наборы процессов",
            status,
        });
    }

    // Шаг 4. Список ожидания (standby list) — мягкий или полный.
    if settings.purge_standby.is_enabled() {
        let (cmd, done_text, title) = match settings.purge_standby {
            StandbyMode::LowPriority => (
                MEMORY_PURGE_LOW_PRIORITY_STANDBY_LIST,
                "очищены страницы с низким приоритетом",
                "Список ожидания (мягкий режим)",
            ),
            StandbyMode::Full => (
                MEMORY_PURGE_STANDBY_LIST,
                "список ожидания полностью очищен",
                "Список ожидания (standby list)",
            ),
            StandbyMode::Off => unreachable!(),
        };

        let status = if !elevated {
            StepStatus::Skipped("нужны права администратора".to_string())
        } else {
            match sys::memory_list_command(cmd) {
                Ok(()) => StepStatus::Done(done_text.to_string()),
                Err(nt) => StepStatus::Failed(sys::ntstatus_text(nt)),
            }
        };
        steps.push(StepResult { title, status });
    }

    let after = sys::memory_status().unwrap_or(before);
    let perf_after = sys::performance_info();
    CleanReport {
        before,
        after,
        perf_before,
        perf_after,
        steps,
        elapsed: start.elapsed(),
        standby_mode: settings.purge_standby,
    }
}

fn trim_working_sets_per_process(settings: &Settings) -> StepStatus {
    let own_pid = std::process::id();
    let processes = sys::process_list();
    let mut total = 0usize;
    let mut trimmed = 0usize;
    let mut excluded = 0usize;
    let mut skipped = 0usize;

    for p in &processes {
        if p.pid == 0 || p.pid == 4 || p.pid == own_pid {
            continue;
        }
        if settings.is_excluded(&p.name) {
            excluded += 1;
            continue;
        }
        total += 1;
        match sys::empty_working_set(p.pid) {
            Ok(()) => trimmed += 1,
            Err(_) => skipped += 1,
        }
    }

    if total == 0 && excluded == 0 {
        return StepStatus::Failed("не удалось получить список процессов".to_string());
    }
    if total == 0 && excluded > 0 {
        return StepStatus::Skipped(format!("все процессы в списке исключений ({excluded})"));
    }
    if trimmed == 0 {
        return StepStatus::Failed(format!(
            "ни один процесс не удалось очистить (пропущено: {skipped}, в исключениях: {excluded})"
        ));
    }

    let mut details = vec![format!("очищено: {trimmed} из {total}")];
    if skipped > 0 {
        details.push(format!("пропущено (защита/права): {skipped}"));
    }
    if excluded > 0 {
        details.push(format!("исключено: {excluded}"));
    }
    StepStatus::Done(details.join(", "))
}

pub fn make_history_entry(run_number: usize, report: &CleanReport) -> HistoryEntry {
    let done = report
        .steps
        .iter()
        .filter(|s| matches!(s.status, StepStatus::Done(_)))
        .count();
    let failed = report
        .steps
        .iter()
        .filter(|s| matches!(s.status, StepStatus::Failed(_)))
        .count();
    let skipped = report
        .steps
        .iter()
        .filter(|s| matches!(s.status, StepStatus::Skipped(_)))
        .count();

    let summary = format!(
        "ok:{done} проп:{skipped} ош:{failed} · standby:{}",
        report.standby_mode.as_str()
    );
    HistoryEntry {
        run_number,
        freed_bytes: report.freed_bytes(),
        before_load: report.before.load_percent,
        after_load: report.after.load_percent,
        elapsed: report.elapsed,
        summary,
    }
}

pub fn exit_code_for(report: &CleanReport) -> i32 {
    let any_failed = report
        .steps
        .iter()
        .any(|s| matches!(s.status, StepStatus::Failed(_)));
    let any_done = report
        .steps
        .iter()
        .any(|s| matches!(s.status, StepStatus::Done(_)));
    if any_failed && !any_done { 1 } else { 0 }
}
