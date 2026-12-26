//! RAM Restore — консольная утилита для освобождения оперативной памяти Windows.
//!
//! Пункт меню «Очистить RAM» выполняет:
//!   1) минимизацию кэша системных файлов (нужны права администратора);
//!   2) вытеснение рабочих наборов процессов (EmptyWorkingSet);
//!   3) очистку списка ожидания standby list (нужны права администратора).

mod clean;
mod sys;
mod ui;

use std::io::{self, Write};

use clean::{CleanReport, Settings, StepStatus, perform_cleanup};
use ui::Ui;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let vt = sys::init_console();
    let ui = Ui::new(vt);
    let code = run(&ui, &args);
    std::process::exit(code);
}

fn run(ui: &Ui, args: &[String]) -> i32 {
    match args.first().map(String::as_str) {
        None => interactive(ui, sys::is_elevated()),
        Some("--elevated-clean") => {
            // Этот режим запускается самой программой после подтверждения UAC:
            // сразу выполняем очистку, показываем отчёт и остаёмся в меню.
            let elevated = sys::is_elevated();
            let report = perform_cleanup(Settings::default(), elevated);
            ui.show_clean_report(&report, elevated, true);
            interactive(ui, elevated)
        }
        Some("clear") | Some("--clear") => cli_clear(ui),
        Some("status") | Some("--status") => cli_status(ui),
        Some("top") | Some("--top") => cli_top(ui),
        Some("--help") | Some("-h") | Some("help") => {
            print_help();
            0
        }
        Some("--version") | Some("-V") => {
            println!("ramrestore {VERSION}");
            0
        }
        Some(other) => {
            println!("Неизвестная команда: {other}\n");
            print_help();
            2
        }
    }
}

fn interactive(ui: &Ui, elevated: bool) -> i32 {
    let mut settings = Settings::default();

    loop {
        let mem = sys::memory_status();
        ui.clear_screen();
        ui.print_header(mem.as_ref(), elevated);

        println!("  {}", ui.bold("Выберите действие:"));
        println!("   1  {}", ui.bold("Очистить RAM"));
        println!(
            "      {}",
            ui.dim("освободить кэш и рабочие наборы процессов")
        );
        println!("   2  Состояние памяти");
        println!("   3  Топ процессов по памяти");
        println!(
            "   4  Настройки очистки {}",
            ui.dim(&format!("(активно шагов: {})", active_steps(&settings)))
        );
        if !elevated {
            println!("   5  Перезапустить от имени администратора");
        }
        println!("   0  Выход");
        println!();

        let Some(choice) = prompt(ui, "Ваш выбор") else {
            return 0;
        };

        match choice.as_str() {
            "1" => do_clear(ui, &settings, elevated),
            "2" => match sys::memory_status() {
                Some(m) => ui.show_status(&m, elevated, true),
                None => {
                    ui.warn("Не удалось получить сведения о памяти.");
                    ui.pause();
                }
            },
            "3" => {
                let _ = sys::enable_privilege("SeDebugPrivilege");
                let processes = sys::process_list();
                ui.show_top_processes(&processes, elevated, true);
            }
            "4" => settings_menu(ui, &mut settings, elevated),
            "5" if !elevated => match sys::relaunch_elevated("") {
                Ok(()) => return 0,
                Err(e) => {
                    ui.warn(&format!("Не удалось перезапустить программу: {e}"));
                    ui.pause();
                }
            },
            "0" | "q" | "exit" | "выход" => return 0,
            "" => continue,
            _ => {
                ui.warn("Такого пункта нет. Введите число от 0 до 5.");
                ui.pause();
            }
        }
    }
}

fn do_clear(ui: &Ui, settings: &Settings, elevated: bool) {
    if !elevated && (settings.purge_standby || settings.clear_file_cache) {
        println!();
        let relaunch = ui.ask_yes_no(
            "Для полной очистки нужны права администратора. Перезапустить программу от имени администратора?",
            true,
        );
        if relaunch {
            match sys::relaunch_elevated("--elevated-clean") {
                Ok(()) => {
                    // Новая копия уже запущена с правами администратора.
                    std::process::exit(0);
                }
                Err(e) => {
                    ui.warn(&format!("Не удалось перезапустить программу: {e}"));
                    println!("  Выполняю очистку в ограниченном режиме...");
                }
            }
        }
    }

    let report = perform_cleanup(*settings, elevated);
    ui.show_clean_report(&report, elevated, true);
}

fn settings_menu(ui: &Ui, settings: &mut Settings, elevated: bool) {
    loop {
        let mem = sys::memory_status();
        ui.clear_screen();
        ui.print_header(mem.as_ref(), elevated);
        ui.print_settings(settings);

        let Some(choice) = prompt(ui, "Что изменить") else {
            return;
        };

        match choice.as_str() {
            "1" => settings.trim_working_sets = !settings.trim_working_sets,
            "2" => settings.purge_standby = !settings.purge_standby,
            "3" => settings.clear_file_cache = !settings.clear_file_cache,
            "0" | "q" => return,
            "" => continue,
            _ => {
                ui.warn("Такого пункта нет. Введите число от 0 до 3.");
                ui.pause();
            }
        }
    }
}

fn active_steps(s: &Settings) -> usize {
    usize::from(s.trim_working_sets)
        + usize::from(s.purge_standby)
        + usize::from(s.clear_file_cache)
}

/// Печатает приглашение и читает строку. `None` означает конец ввода (EOF).
fn prompt(ui: &Ui, label: &str) -> Option<String> {
    print!("  {}: ", ui.bold(label));
    let _ = io::stdout().flush();
    let mut line = String::new();
    match io::stdin().read_line(&mut line) {
        Ok(0) => {
            println!();
            None
        }
        Ok(_) => Some(line.trim().to_string()),
        Err(_) => None,
    }
}

fn cli_clear(ui: &Ui) -> i32 {
    let elevated = sys::is_elevated();
    let report = perform_cleanup(Settings::default(), elevated);
    ui.show_clean_report(&report, elevated, false);
    exit_code_for(&report)
}

fn exit_code_for(report: &CleanReport) -> i32 {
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

fn cli_status(ui: &Ui) -> i32 {
    match sys::memory_status() {
        Some(m) => {
            ui.show_status(&m, sys::is_elevated(), false);
            0
        }
        None => {
            eprintln!("Не удалось получить сведения о памяти.");
            1
        }
    }
}

fn cli_top(ui: &Ui) -> i32 {
    let _ = sys::enable_privilege("SeDebugPrivilege");
    let processes = sys::process_list();
    if processes.is_empty() {
        eprintln!("Не удалось получить список процессов.");
        return 1;
    }
    ui.show_top_processes(&processes, sys::is_elevated(), false);
    0
}

fn print_help() {
    println!(
        "\
RAM Restore {VERSION} — очистка оперативной памяти Windows

Использование:
  ramrestore              запустить интерактивное меню
  ramrestore clear        очистить память один раз и выйти
  ramrestore status       показать состояние памяти
  ramrestore top          показать топ процессов по потреблению памяти
  ramrestore --help       эта справка
  ramrestore --version    версия программы

Что делает очистка:
  • вытесняет рабочие наборы процессов (EmptyWorkingSet);
  • минимизирует кэш системных файлов (SetSystemFileCacheSize);
  • очищает список ожидания standby list (NtSetSystemInformation).

Список ожидания и кэш системных файлов очищаются только при запуске
от имени администратора. Без прав администратора очищаются только
рабочие наборы доступных процессов. Данные программ не теряются:
вытесненные страницы при необходимости снова читаются с диска."
    );
}
