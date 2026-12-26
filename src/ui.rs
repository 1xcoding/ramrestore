//! Консольный интерфейс: оформление, меню, таблицы, отчёт, история и мониторинг.

use std::collections::HashMap;
use std::io::{self, Write};

use crate::clean::{CleanReport, HistoryEntry, StepStatus};
use crate::config::Settings;
use crate::sys::{MemoryStatus, PerfInfo, ProcessInfo};

const RESET: &str = "\x1b[0m";
const BOLD: &str = "\x1b[1m";
const DIM: &str = "\x1b[2m";
const RED: &str = "\x1b[31m";
const GREEN: &str = "\x1b[32m";
const YELLOW: &str = "\x1b[33m";
const CYAN: &str = "\x1b[36m";

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
const MIB: f64 = 1024.0 * 1024.0;

pub struct Ui {
    pub vt: bool,
}

impl Ui {
    pub fn new(vt: bool) -> Self {
        Self { vt }
    }

    fn paint(&self, code: &str, text: &str) -> String {
        if self.vt {
            format!("{code}{text}{RESET}")
        } else {
            text.to_string()
        }
    }

    pub fn bold(&self, text: &str) -> String {
        self.paint(BOLD, text)
    }

    pub fn dim(&self, text: &str) -> String {
        self.paint(DIM, text)
    }

    pub fn ok(&self, text: &str) {
        println!("  {}", self.green(text));
    }

    pub fn warn(&self, text: &str) {
        println!("  {}", self.yellow(text));
    }

    pub fn err(&self, text: &str) {
        println!("  {}", self.red(text));
    }

    pub fn green(&self, text: &str) -> String {
        self.paint(GREEN, text)
    }

    pub fn yellow(&self, text: &str) -> String {
        self.paint(YELLOW, text)
    }

    pub fn red(&self, text: &str) -> String {
        self.paint(RED, text)
    }

    pub fn cyan(&self, text: &str) -> String {
        self.paint(CYAN, text)
    }

    pub fn clear_screen(&self) {
        if self.vt {
            print!("\x1b[2J\x1b[H");
        } else {
            print!("{}", "\n".repeat(40));
        }
        let _ = io::stdout().flush();
    }

    pub fn print_header(&self, mem: Option<&MemoryStatus>, elevated: bool) {
        let title = self.bold(&format!("RAM Restore {}", env!("CARGO_PKG_VERSION")));
        println!(
            "  {title}  {}",
            self.dim("очистка и мониторинг памяти Windows")
        );
        println!("  {}", self.dim(&"─".repeat(66)));
        println!();

        match mem {
            Some(m) => self.print_memory_line(m),
            None => println!("  {}", self.red("Не удалось получить сведения о памяти.")),
        }

        if elevated {
            println!(
                "  Права:  {}  {}",
                self.green("администратор ✓"),
                self.dim("доступны все режимы очистки")
            );
        } else {
            println!(
                "  Права:  {}  {}",
                self.yellow("ограниченные"),
                self.dim("для кэша/standby нужен перезапуск от имени администратора")
            );
        }
        println!();
    }

    pub fn print_memory_line(&self, m: &MemoryStatus) {
        let used = m.used_phys();
        let bar = self.memory_bar(m.load_percent, 22);
        let pct_text = format!("{:>3}%", m.load_percent);
        let colored_pct = if m.load_percent >= 85 {
            self.red(&pct_text)
        } else if m.load_percent >= 65 {
            self.yellow(&pct_text)
        } else {
            self.green(&pct_text)
        };
        println!(
            "  Память: {bar} {colored_pct}  {}",
            self.dim(&format!(
                "занято {} из {} · свободно {}",
                fmt_gb(used),
                fmt_gb(m.total_phys),
                fmt_gb(m.avail_phys)
            ))
        );
    }

    pub fn memory_bar(&self, percent: u32, width: usize) -> String {
        let pct = percent.min(100) as usize;
        let filled = (pct * width + 50) / 100;
        let (full, empty) = if self.vt { ("█", "░") } else { ("#", "-") };
        let bar = format!("{}{}", full.repeat(filled), empty.repeat(width - filled));
        let color = if pct >= 85 {
            RED
        } else if pct >= 65 {
            YELLOW
        } else {
            GREEN
        };
        self.paint(color, &format!("[{bar}]"))
    }

    pub fn show_status(
        &self,
        m: &MemoryStatus,
        perf: Option<&PerfInfo>,
        elevated: bool,
        interactive: bool,
    ) {
        if interactive {
            self.clear_screen();
        }
        self.print_header(Some(m), elevated);

        println!("  {}", self.bold("Физическая и виртуальная память"));
        println!();
        row(self, "Физическая память, всего", &fmt_gb(m.total_phys));
        row(
            self,
            "Занято",
            &format!("{}  ({}%)", fmt_gb(m.used_phys()), m.load_percent),
        );
        row(self, "Свободно / доступно", &fmt_gb(m.avail_phys));
        row(self, "Файл подкачки, всего", &fmt_gb(m.total_page_file));
        row(self, "Файл подкачки, свободно", &fmt_gb(m.avail_page_file));

        if let Some(p) = perf {
            println!();
            println!("  {}", self.bold("Кэш, выделенная память и ядро"));
            println!();
            row(self, "Системный кэш", &fmt_gb(p.system_cache));
            row(
                self,
                "Выделено (Commit)",
                &format!(
                    "{} из {}  (пик: {})",
                    fmt_gb(p.commit_total),
                    fmt_gb(p.commit_limit),
                    fmt_gb(p.commit_peak)
                ),
            );
            row(
                self,
                "Пулы ядра (paged / nonpaged)",
                &format!(
                    "{}  ({} / {})",
                    fmt_mb(p.kernel_total),
                    fmt_mb(p.kernel_paged),
                    fmt_mb(p.kernel_nonpaged)
                ),
            );
            row(
                self,
                "Процессы / потоки / дескрипторы",
                &format!("{} / {} / {}", p.process_count, p.thread_count, p.handle_count),
            );
        }

        println!();
        println!(
            "  {}",
            self.dim(
                "«Занято» включает рабочие наборы процессов, кэш файлов и standby list.\n  \
                 Очистка не закрывает программы — вытесненные страницы при необходимости\n  \
                 снова читаются с диска."
            )
        );
        println!();
        if interactive {
            self.pause();
        }
    }

    pub fn show_top_processes(
        &self,
        processes: &[ProcessInfo],
        limit: usize,
        grouped: bool,
        elevated: bool,
        interactive: bool,
    ) {
        if interactive {
            self.clear_screen();
        }
        let mem = crate::sys::memory_status();
        self.print_header(mem.as_ref(), elevated);

        if grouped {
            self.print_grouped_processes(processes, limit);
        } else {
            self.print_flat_processes(processes, limit);
        }

        println!();
        println!(
            "  {}",
            self.dim("Рабочий набор — физическая RAM прямо сейчас; Commit — приватная выделенная память.")
        );
        println!();
        if interactive {
            self.pause();
        }
    }

    fn print_flat_processes(&self, processes: &[ProcessInfo], limit: usize) {
        let filtered: Vec<&ProcessInfo> = processes.iter().filter(|p| p.pid != 0).collect();
        let shown: Vec<&ProcessInfo> = filtered.iter().copied().take(limit).collect();

        println!(
            "  {}  {}",
            self.bold("Топ процессов по памяти"),
            self.dim(&format!("(показаны {} из {})", shown.len(), filtered.len()))
        );
        println!();
        println!(
            "  {:>3}  {:>6}  {:<28}  {:>12}  {:>12}",
            self.dim("№"),
            self.dim("PID"),
            self.dim("Процесс"),
            self.dim("Рабочий набор"),
            self.dim("Commit")
        );
        println!("  {}", self.dim(&"─".repeat(69)));

        if shown.is_empty() {
            println!("  {}", self.yellow("Список процессов пуст."));
            return;
        }
        for (i, p) in shown.iter().enumerate() {
            println!(
                "  {:>3}  {:>6}  {:<28}  {:>12}  {:>12}",
                i + 1,
                p.pid,
                fit(&p.name, 28),
                fmt_proc_size(p.working_set),
                fmt_proc_size(p.private_commit)
            );
        }

        let sum_ws: u64 = shown.iter().map(|p| p.working_set).sum();
        let all_ws: u64 = filtered.iter().map(|p| p.working_set).sum();
        println!("  {}", self.dim(&"─".repeat(69)));
        println!(
            "  Сумма по показанным: {}   {}",
            self.bold(&fmt_mb(sum_ws)),
            self.dim(&format!("(по всем процессам: {})", fmt_mb(all_ws)))
        );
    }

    fn print_grouped_processes(&self, processes: &[ProcessInfo], limit: usize) {
        let mut groups: HashMap<String, (usize, u64, u64)> = HashMap::new();
        for p in processes.iter().filter(|p| p.pid != 0) {
            let entry = groups.entry(p.name.clone()).or_insert((0, 0, 0));
            entry.0 += 1;
            entry.1 = entry.1.saturating_add(p.working_set);
            entry.2 = entry.2.saturating_add(p.private_commit);
        }
        let mut sorted: Vec<(String, usize, u64, u64)> = groups
            .into_iter()
            .map(|(name, (cnt, ws, commit))| (name, cnt, ws, commit))
            .collect();
        sorted.sort_by_key(|a| std::cmp::Reverse(a.2));

        let total_groups = sorted.len();
        let shown: Vec<&(String, usize, u64, u64)> = sorted.iter().take(limit).collect();

        println!(
            "  {}  {}",
            self.bold("Топ программ (сгруппировано по имени)"),
            self.dim(&format!("(показаны {} из {})", shown.len(), total_groups))
        );
        println!();
        println!(
            "  {:>3}  {:>5}  {:<29}  {:>12}  {:>12}",
            self.dim("№"),
            self.dim("Шт."),
            self.dim("Программа"),
            self.dim("Рабочий набор"),
            self.dim("Commit")
        );
        println!("  {}", self.dim(&"─".repeat(69)));

        if shown.is_empty() {
            println!("  {}", self.yellow("Список процессов пуст."));
            return;
        }
        for (i, (name, count, ws, commit)) in shown.iter().enumerate() {
            println!(
                "  {:>3}  {:>5}  {:<29}  {:>12}  {:>12}",
                i + 1,
                count,
                fit(name, 29),
                fmt_proc_size(*ws),
                fmt_proc_size(*commit)
            );
        }

        let sum_ws: u64 = shown.iter().map(|g| g.2).sum();
        let all_ws: u64 = sorted.iter().map(|g| g.2).sum();
        println!("  {}", self.dim(&"─".repeat(69)));
        println!(
            "  Сумма по показанным: {}   {}",
            self.bold(&fmt_mb(sum_ws)),
            self.dim(&format!("(по всем группам: {})", fmt_mb(all_ws)))
        );
    }

    pub fn print_settings(&self, s: &Settings) {
        let mark = |on: bool| {
            if on {
                format!("[{}] включено", self.green("x"))
            } else {
                "[ ] выключено".to_string()
            }
        };
        let excl_text = if s.exclusions.is_empty() {
            self.dim("пусто")
        } else {
            self.cyan(&format!("{} шт. ({})", s.exclusions.len(), fit(&s.exclusions.join(", "), 34)))
        };

        println!("  {}", self.bold("Настройки очистки"));
        println!("  {}", self.dim(&"─".repeat(66)));
        println!();
        println!("   1  Рабочие наборы процессов       {}", mark(s.trim_working_sets));
        println!("   2  Режим ядра для рабочих наборов {}", mark(s.use_kernel_trim));
        println!(
            "      {}",
            self.dim("быстрее, но игнорирует список исключений (нужен администратор)")
        );
        println!(
            "   3  Список ожидания (standby)      {}",
            self.cyan(s.purge_standby.label_ru())
        );
        println!("   4  Кэш системных файлов           {}", mark(s.clear_file_cache));
        println!("   5  Сброс modified list на диск    {}", mark(s.flush_modified_list));
        println!("   6  Исключения процессов           {}", excl_text);
        println!();
        println!(
            "   7  Пресет: {}   8  Пресет: {}   9  Пресет: {}",
            self.green("Безопасный"),
            self.cyan("Максимум"),
            self.yellow("Игровой")
        );
        println!(
            "   s  Сохранить настройки в config.ini"
        );
        println!("   0  Назад");
        println!();
    }

    pub fn show_clean_report(&self, r: &CleanReport, elevated: bool, interactive: bool) {
        if interactive {
            self.clear_screen();
            self.print_header(Some(&r.after), elevated);
        }
        println!();
        println!("  {}", self.bold("Отчёт об очистке оперативной памяти"));
        println!("  {}", self.dim(&"─".repeat(66)));
        println!();
        println!(
            "  До очистки:    занято {} из {}  ·  свободно {} ({}%)",
            self.bold(&fmt_gb(r.before.used_phys())),
            fmt_gb(r.before.total_phys),
            fmt_gb(r.before.avail_phys),
            r.before.load_percent
        );
        println!();

        if r.steps.is_empty() {
            println!(
                "  {}",
                self.yellow("Все шаги очистки отключены в настройках — ничего не сделано.")
            );
            println!();
            if interactive {
                self.pause();
            }
            return;
        }

        for (i, step) in r.steps.iter().enumerate() {
            let (colored_title, detail, color) = match &step.status {
                StepStatus::Done(detail) => (
                    self.green(&format!("✓ {}", step.title)),
                    detail.clone(),
                    GREEN,
                ),
                StepStatus::Skipped(detail) => (
                    self.yellow(&format!("• {}", step.title)),
                    format!("пропущено: {detail}"),
                    YELLOW,
                ),
                StepStatus::Failed(detail) => (
                    self.red(&format!("✗ {}", step.title)),
                    format!("ошибка: {detail}"),
                    RED,
                ),
            };
            println!(
                "  {} {}",
                self.dim(&format!("{}/{}", i + 1, r.steps.len())),
                colored_title
            );
            println!("        {}", self.paint(color, &detail));
        }

        println!();
        println!(
            "  После очистки: занято {} из {}  ·  свободно {} ({}%)",
            self.bold(&fmt_gb(r.after.used_phys())),
            fmt_gb(r.after.total_phys),
            fmt_gb(r.after.avail_phys),
            r.after.load_percent
        );
        println!();

        let freed = r.freed_bytes();
        if freed > 0 {
            println!(
                "  {} {}   {}",
                self.green("Освобождено:"),
                self.bold(&format!("+{}", fmt_gb(freed as u64))),
                self.dim(&format!("(за {})", fmt_duration(r.elapsed)))
            );
        } else {
            println!(
                "  {} {}   {}",
                self.yellow("Свободная память не увеличилась"),
                self.dim(&format!("(изменение: {})", signed_bytes(freed))),
                self.dim(&format!("за {}", fmt_duration(r.elapsed)))
            );
        }

        if let Some(cache_delta) = r.cache_freed_bytes()
            && cache_delta != 0
        {
            println!(
                "  {} {}",
                self.dim("Системный кэш:"),
                self.dim(&format!("изменение {}", signed_bytes(-cache_delta)))
            );
        }

        if !elevated && r.has_skipped() {
            println!();
            println!(
                "  {}",
                self.yellow(
                    "Часть шагов пропущена: для полной очистки выберите в меню\n  \
                     «Перезапустить от имени администратора»."
                )
            );
        }

        println!();
        if interactive {
            self.pause();
        }
    }

    pub fn show_history(&self, history: &[HistoryEntry], elevated: bool) {
        self.clear_screen();
        let mem = crate::sys::memory_status();
        self.print_header(mem.as_ref(), elevated);

        println!("  {}", self.bold("История очисток за текущую сессию"));
        println!();
        if history.is_empty() {
            println!("  {}", self.dim("В этой сессии очисток ещё не было."));
            println!();
            self.pause();
            return;
        }

        println!(
            "  {:>3}  {:>11}  {:>11}  {:>8}  {}",
            self.dim("#"),
            self.dim("Изменение"),
            self.dim("Загрузка"),
            self.dim("Время"),
            self.dim("Итог")
        );
        println!("  {}", self.dim(&"─".repeat(64)));

        for entry in history {
            let delta = signed_bytes(entry.freed_bytes);
            let load = format!("{}% → {}%", entry.before_load, entry.after_load);
            println!(
                "  {:>3}  {:>11}  {:>11}  {:>8}  {}",
                entry.run_number,
                delta,
                load,
                fmt_duration(entry.elapsed),
                self.dim(&entry.summary)
            );
        }

        println!();
        self.pause();
    }

    pub fn pause(&self) {
        print!("  {}", self.dim("Нажмите Enter, чтобы продолжить... "));
        let _ = io::stdout().flush();
        let mut line = String::new();
        let _ = io::stdin().read_line(&mut line);
    }

    pub fn ask_yes_no(&self, question: &str, default_yes: bool) -> bool {
        let hint = if default_yes { "[Д/н]" } else { "[д/Н]" };
        loop {
            print!("  {question} {hint}: ");
            let _ = io::stdout().flush();
            let mut line = String::new();
            match io::stdin().read_line(&mut line) {
                Ok(0) | Err(_) => return default_yes,
                Ok(_) => {}
            }
            let answer = line.trim().to_lowercase();
            if answer.is_empty() {
                return default_yes;
            }
            let first = answer.chars().next().unwrap_or(' ');
            if first == 'д' || first == 'y' || first == '1' {
                return true;
            }
            if first == 'н' || first == 'n' || first == '0' {
                return false;
            }
            println!("  {}", self.yellow("Ответьте «д» (да) или «н» (нет)."));
        }
    }
}

fn row(ui: &Ui, label: &str, value: &str) {
    println!("  {:<32} {}", label, ui.bold(value));
}

pub fn fmt_gb(bytes: u64) -> String {
    format!("{:.2} ГБ", bytes as f64 / GIB)
}

pub fn fmt_mb(bytes: u64) -> String {
    if bytes as f64 >= GIB {
        fmt_gb(bytes)
    } else {
        format!("{:.0} МБ", bytes as f64 / MIB)
    }
}

fn fmt_proc_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:>8.1} МБ", bytes as f64 / MIB)
    } else {
        format!("{:>8} КБ", bytes / 1024)
    }
}

pub fn signed_bytes(delta: i64) -> String {
    let sign = if delta >= 0 { "+" } else { "−" };
    let abs = delta.unsigned_abs();
    format!("{sign}{}", fmt_gb(abs))
}

pub fn fmt_duration(d: std::time::Duration) -> String {
    let secs = d.as_secs_f64();
    if secs < 0.995 {
        format!("{secs:.2} с")
    } else {
        format!("{secs:.1} с")
    }
}

fn fit(s: &str, width: usize) -> String {
    let count = s.chars().count();
    if count <= width {
        s.to_string()
    } else if width > 1 {
        let mut out: String = s.chars().take(width - 1).collect();
        out.push('…');
        out
    } else {
        s.chars().take(width).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_and_truncates_names() {
        assert_eq!(fit("chrome.exe", 12), "chrome.exe");
        assert_eq!(fit("very-long-process-name.exe", 10), "very-long…");
        assert_eq!(fit("abc", 0), "");
    }

    #[test]
    fn formats_sizes() {
        assert_eq!(fmt_gb(1024 * 1024 * 1024), "1.00 ГБ");
        assert_eq!(fmt_mb(512 * 1024 * 1024), "512 МБ");
        assert_eq!(fmt_mb(3 * 1024 * 1024 * 1024), "3.00 ГБ");
    }

    #[test]
    fn formats_signed_delta() {
        assert_eq!(signed_bytes(1024 * 1024 * 1024), "+1.00 ГБ");
        assert_eq!(signed_bytes(-(1024 * 1024 * 1024)), "−1.00 ГБ");
    }
}
