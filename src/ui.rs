//! Консольный интерфейс: оформление, меню, таблицы и отчёт об очистке.

use std::io::{self, Write};

use crate::clean::{CleanReport, Settings, StepStatus};
use crate::sys::{MemoryStatus, ProcessInfo};

const RESET: &str = "\x1b[0m";
const BOLD: &str = "\x1b[1m";
const DIM: &str = "\x1b[2m";
const RED: &str = "\x1b[31m";
const GREEN: &str = "\x1b[32m";
const YELLOW: &str = "\x1b[33m";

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

    pub fn warn(&self, text: &str) {
        println!("  {}", self.yellow(text));
    }

    fn green(&self, text: &str) -> String {
        self.paint(GREEN, text)
    }

    fn yellow(&self, text: &str) -> String {
        self.paint(YELLOW, text)
    }

    fn red(&self, text: &str) -> String {
        self.paint(RED, text)
    }

    pub fn clear_screen(&self) {
        if self.vt {
            print!("\x1b[2J\x1b[H");
        } else {
            print!("{}", "\n".repeat(40));
        }
        let _ = io::stdout().flush();
    }

    /// Шапка экрана: название, состояние памяти и статус прав.
    pub fn print_header(&self, mem: Option<&MemoryStatus>, elevated: bool) {
        let title = self.bold("RAM Restore");
        println!(
            "  {title}  {}",
            self.dim("очистка оперативной памяти Windows")
        );
        println!("  {}", self.dim(&"─".repeat(62)));
        println!();

        match mem {
            Some(m) => self.print_memory_line(m),
            None => println!("  {}", self.red("Не удалось получить сведения о памяти.")),
        }

        if elevated {
            println!(
                "  Права:  {}  {}",
                self.green("администратор ✓"),
                self.dim("доступны все шаги очистки")
            );
        } else {
            println!(
                "  Права:  {}  {}",
                self.yellow("ограниченные"),
                self.dim("полная очистка — после перезапуска от имени администратора")
            );
        }
        println!();
    }

    pub fn print_memory_line(&self, m: &MemoryStatus) {
        let used = m.used_phys();
        let bar = self.memory_bar(m.load_percent, 22);
        let load_color = |t: &str| {
            if m.load_percent >= 85 {
                self.red(t)
            } else if m.load_percent >= 65 {
                self.yellow(t)
            } else {
                self.green(t)
            }
        };
        println!(
            "  Память: {bar} {}  {}",
            load_color(&format!("{:>3}%", m.load_percent)),
            self.dim(&format!(
                "занято {} из {} · свободно {}",
                fmt_gb(used),
                fmt_gb(m.total_phys),
                fmt_gb(m.avail_phys)
            ))
        );
    }

    fn memory_bar(&self, percent: u32, width: usize) -> String {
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

    pub fn show_status(&self, m: &MemoryStatus, elevated: bool, interactive: bool) {
        if interactive {
            self.clear_screen();
        }
        self.print_header(Some(m), elevated);

        println!("  {}", self.bold("Подробные сведения о памяти"));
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

        println!();
        println!(
            "  {}",
            self.dim(
                "«Занято» включает рабочие наборы процессов, кэш файлов и список ожидания.\n  \
                 Очистка вытесняет кэш и рабочие наборы — приложение при необходимости\n  \
                 перечитает данные с диска, потери данных не происходит."
            )
        );
        println!();
        if interactive {
            self.pause();
        }
    }

    pub fn show_top_processes(&self, processes: &[ProcessInfo], elevated: bool, interactive: bool) {
        if interactive {
            self.clear_screen();
        }
        let mem = crate::sys::memory_status();
        self.print_header(mem.as_ref(), elevated);

        let limit = 15;
        println!(
            "  {}  {}",
            self.bold("Топ процессов по потреблению памяти"),
            self.dim(&format!("(показаны {limit} из {})", processes.len()))
        );
        println!();
        println!(
            "  {:>3}  {:>6}  {:<30}  {:>12}",
            self.dim("№"),
            self.dim("PID"),
            self.dim("Процесс"),
            self.dim("Рабочий набор")
        );
        println!("  {}", self.dim(&"─".repeat(58)));

        // PID 0 — процесс простоя, его рабочий набор не отображается.
        let shown: Vec<&ProcessInfo> = processes
            .iter()
            .filter(|p| p.pid != 0)
            .take(limit)
            .collect();
        if shown.is_empty() {
            println!("  {}", self.yellow("Список процессов пуст."));
        }
        for (i, p) in shown.iter().enumerate() {
            let name = fit(&p.name, 30);
            let size = if p.working_set >= 1024 * 1024 {
                format!("{:>9.1} МБ", p.working_set as f64 / MIB)
            } else {
                format!("{:>9} КБ", p.working_set / 1024)
            };
            println!("  {:>3}  {:>6}  {:<30}  {:>12}", i + 1, p.pid, name, size);
        }

        let sum: u64 = shown.iter().map(|p| p.working_set).sum();
        let all: u64 = processes.iter().map(|p| p.working_set).sum();
        println!("  {}", self.dim(&"─".repeat(58)));
        println!(
            "  Сумма по показанным: {}   {}",
            self.bold(&fmt_mb(sum)),
            self.dim(&format!("(по всем процессам: {})", fmt_mb(all)))
        );
        println!();
        println!(
            "  {}",
            self.dim(
                "Рабочий набор — физическая память, которую процесс использует в данный момент."
            )
        );
        println!();
        if interactive {
            self.pause();
        }
    }

    pub fn print_settings(&self, s: &Settings) {
        let mark = |on: bool| {
            if on {
                format!("[{}] включено", self.green("x"))
            } else {
                "[ ] выключено".to_string()
            }
        };
        println!("  {}", self.bold("Настройки очистки"));
        println!("  {}", self.dim(&"─".repeat(62)));
        println!();
        println!(
            "   1  Рабочие наборы процессов      {}",
            mark(s.trim_working_sets)
        );
        println!(
            "      {}",
            self.dim("вытесняет память работающих программ (они продолжат работать)")
        );
        println!();
        println!(
            "   2  Список ожидания (standby)     {}",
            mark(s.purge_standby)
        );
        println!(
            "      {}",
            self.dim(
                "освобождает кэш файлов, который система держит в RAM  ·  нужен администратор"
            )
        );
        println!();
        println!(
            "   3  Кэш системных файлов          {}",
            mark(s.clear_file_cache)
        );
        println!(
            "      {}",
            self.dim("минимизирует кэш файловой системы Windows  ·  нужен администратор")
        );
        println!();
        println!("   0  Назад");
        println!();
    }

    /// Итоговый отчёт после очистки.
    pub fn show_clean_report(&self, r: &CleanReport, elevated: bool, interactive: bool) {
        if interactive {
            self.clear_screen();
            self.print_header(Some(&r.after), elevated);
        }
        println!();
        println!("  {}", self.bold("Очистка оперативной памяти"));
        println!("  {}", self.dim(&"─".repeat(62)));
        println!();
        println!(
            "  До очистки:    занято {} из {}  ·  свободно {}",
            self.bold(&fmt_gb(r.before.used_phys())),
            fmt_gb(r.before.total_phys),
            fmt_gb(r.before.avail_phys)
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
            let (icon, colored_title, detail, color) = match &step.status {
                StepStatus::Done(detail) => (
                    "✓",
                    self.green(&format!("✓ {}", step.title)),
                    detail.clone(),
                    GREEN,
                ),
                StepStatus::Skipped(detail) => (
                    "•",
                    self.yellow(&format!("• {}", step.title)),
                    format!("пропущено: {detail}"),
                    YELLOW,
                ),
                StepStatus::Failed(detail) => (
                    "✗",
                    self.red(&format!("✗ {}", step.title)),
                    format!("ошибка: {detail}"),
                    RED,
                ),
            };
            let _ = icon;
            println!(
                "  {} {}",
                self.dim(&format!("{}/{}", i + 1, r.steps.len())),
                colored_title
            );
            println!("        {}", self.paint(color, &detail));
        }

        println!();
        println!(
            "  После очистки: занято {} из {}  ·  свободно {}",
            self.bold(&fmt_gb(r.after.used_phys())),
            fmt_gb(r.after.total_phys),
            fmt_gb(r.after.avail_phys)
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

        if !elevated && (self.has_skipped(r)) {
            println!();
            println!(
                "  {}",
                self.yellow(
                    "Часть шагов пропущена: для полной очистки перезапустите программу\n  от имени администратора (пункт меню «Перезапуск от администратора»)."
                )
            );
        }

        println!();
        println!(
            "  {}",
            self.dim(
                "Примечание: очищается только кэш и рабочие наборы; программы и данные не затрагиваются.\n  \
                 Если система снова загрузит нужные страницы с диска — это нормально."
            )
        );
        println!();
        if interactive {
            self.pause();
        }
    }

    fn has_skipped(&self, r: &CleanReport) -> bool {
        r.steps
            .iter()
            .any(|s| matches!(s.status, StepStatus::Skipped(_)))
    }

    pub fn pause(&self) {
        print!(
            "  {}",
            self.dim("Нажмите Enter, чтобы вернуться в меню... ")
        );
        let _ = io::stdout().flush();
        let mut line = String::new();
        let _ = io::stdin().read_line(&mut line);
        if line.is_empty() {
            // EOF (например, ввод перенаправлен) — просто продолжаем.
        }
    }

    /// Задаёт вопрос «да/нет». Пустой ответ = значение по умолчанию.
    pub fn ask_yes_no(&self, question: &str, default_yes: bool) -> bool {
        let hint = if default_yes { "[Д/н]" } else { "[д/Н]" };
        loop {
            print!("  {question} {hint}: ");
            let _ = io::stdout().flush();
            let mut line = String::new();
            match io::stdin().read_line(&mut line) {
                Ok(0) => return default_yes, // EOF
                Ok(_) => {}
                Err(_) => return default_yes,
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
    println!("  {:<28} {}", label, ui.bold(value));
}

/// Форматирует байты как ГиБ с двумя знаками (например, «15.80 ГБ»).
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

fn signed_bytes(delta: i64) -> String {
    let sign = if delta >= 0 { "+" } else { "−" };
    let abs = delta.unsigned_abs();
    format!("{sign}{}", fmt_gb(abs))
}

fn fmt_duration(d: std::time::Duration) -> String {
    let secs = d.as_secs_f64();
    if secs < 0.995 {
        format!("{:.2} с", secs)
    } else {
        format!("{:.1} с", secs)
    }
}

/// Обрезает строку по символам до заданной ширины (с многоточием).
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

    #[test]
    fn counts_active_steps() {
        let mut s = Settings::default();
        assert_eq!(crate::active_steps(&s), 3);
        s.purge_standby = false;
        assert_eq!(crate::active_steps(&s), 2);
    }
}
