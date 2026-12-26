//! Логика очистки оперативной памяти и формирования отчёта.

use std::time::{Duration, Instant};

use crate::sys::{self, MemoryStatus};

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// Вытеснять рабочие наборы процессов (EmptyWorkingSet).
    pub trim_working_sets: bool,
    /// Очищать список ожидания (standby list) — требует администратора.
    pub purge_standby: bool,
    /// Минимизировать кэш системных файлов — требует администратора.
    pub clear_file_cache: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            trim_working_sets: true,
            purge_standby: true,
            clear_file_cache: true,
        }
    }
}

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
    pub steps: Vec<StepResult>,
    pub elapsed: Duration,
}

impl CleanReport {
    /// Насколько вырос объём доступной физической памяти (со знаком).
    pub fn freed_bytes(&self) -> i64 {
        self.after.avail_phys as i64 - self.before.avail_phys as i64
    }
}

/// Выполняет выбранные шаги очистки и возвращает отчёт.
pub fn perform_cleanup(settings: Settings, elevated: bool) -> CleanReport {
    let start = Instant::now();
    let before = sys::memory_status().unwrap_or(MemoryStatus {
        total_phys: 0,
        avail_phys: 0,
        total_page_file: 0,
        avail_page_file: 0,
        load_percent: 0,
    });

    // Привилегии действуют только при повышенном токене (администратор).
    // Без них шаги просто не выполнятся — вызовы вернут ошибку доступа.
    let _ = sys::enable_privilege("SeIncreaseQuotaPrivilege");
    let _ = sys::enable_privilege("SeProfileSingleProcessPrivilege");
    let _ = sys::enable_privilege("SeDebugPrivilege");

    let mut steps = Vec::new();

    // Шаг 1. Кэш системных файлов. Делаем до очистки списка ожидания,
    // чтобы вытесненные из кэша страницы тоже были освобождены.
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

    // Шаг 2. Рабочие наборы процессов.
    if settings.trim_working_sets {
        let own_pid = std::process::id();
        let processes = sys::process_list();
        let mut skipped = 0usize;
        let mut total = 0usize;
        let mut processes_trimmed = 0usize;
        for p in &processes {
            if p.pid == 0 || p.pid == 4 || p.pid == own_pid {
                continue;
            }
            total += 1;
            match sys::empty_working_set(p.pid) {
                Ok(()) => processes_trimmed += 1,
                Err(_) => skipped += 1,
            }
        }

        let status = if total == 0 {
            StepStatus::Failed("не удалось получить список процессов".to_string())
        } else if processes_trimmed == 0 {
            StepStatus::Failed(format!(
                "ни один процесс не удалось очистить (пропущено {skipped})"
            ))
        } else if skipped > 0 {
            StepStatus::Done(format!(
                "очищено процессов: {processes_trimmed} из {total}, пропущено: {skipped}"
            ))
        } else {
            StepStatus::Done(format!("очищено процессов: {processes_trimmed} из {total}"))
        };
        steps.push(StepResult {
            title: "Рабочие наборы процессов",
            status,
        });
    }

    // Шаг 3. Список ожидания — основной источник «занятой» памяти,
    // которую система держит как кэш.
    if settings.purge_standby {
        let status = if !elevated {
            StepStatus::Skipped("нужны права администратора".to_string())
        } else {
            match sys::purge_standby_list() {
                Ok(()) => StepStatus::Done("список ожидания очищен".to_string()),
                Err(nt) => StepStatus::Failed(format!("NTSTATUS 0x{:08X}", nt as u32)),
            }
        };
        steps.push(StepResult {
            title: "Список ожидания (standby list)",
            status,
        });
    }

    let after = sys::memory_status().unwrap_or(before);
    CleanReport {
        before,
        after,
        steps,
        elapsed: start.elapsed(),
    }
}
