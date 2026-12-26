//! RAM Restore — консольная утилита для очистки и мониторинга памяти Windows.

mod clean;
mod config;
mod sys;
mod ui;

use std::io::{self, Write};
use std::time::{Duration, Instant};

use clean::{HistoryEntry, exit_code_for, make_history_entry, perform_cleanup};
use config::Settings;
use ui::{Ui, fmt_duration, fmt_gb, signed_bytes};

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let vt = sys::init_console();
    let ui = Ui::new(vt);
    let code = run(&ui, &args);
    std::process::exit(code);
}

fn run(ui: &Ui, args: &[String]) -> i32 {
    let mut settings = Settings::load();

    match args.first().map(String::as_str) {
        None => interactive(ui, &mut settings, sys::is_elevated()),
        Some("--elevated-clean") => {
            if let Err(e) = settings.apply_flags(&args[1..]) {
                eprintln!("Ошибка аргументов: {e}");
                return 2;
            }
            let elevated = sys::is_elevated();
            let report = perform_cleanup(&settings, elevated);
            let mut history = vec![make_history_entry(1, &report)];
            ui.show_clean_report(&report, elevated, true);
            interactive_with_history(ui, &mut settings, &mut history, elevated)
        }
        Some("clear") | Some("--clear") => cli_clear(ui, &mut settings, &args[1..]),
        Some("status") | Some("--status") => cli_status(ui),
        Some("top") | Some("--top") => cli_top(ui, &args[1..]),
        Some("watch") | Some("--watch") => cli_watch(ui, &mut settings, &args[1..]),
        Some("--help") | Some("-h") | Some("help") => {
            print_help();
            0
        }
        Some("--version") | Some("-V") => {
            println!("ramrestore {VERSION}");
            0
        }
        Some(other) => {
            eprintln!("Неизвестная команда: {other}\n");
            print_help();
            2
        }
    }
}

fn interactive(ui: &Ui, settings: &mut Settings, elevated: bool) -> i32 {
    let mut history = Vec::new();
    interactive_with_history(ui, settings, &mut history, elevated)
}

fn interactive_with_history(
    ui: &Ui,
    settings: &mut Settings,
    history: &mut Vec<HistoryEntry>,
    elevated: bool,
) -> i32 {
    loop {
        let mem = sys::memory_status();
        ui.clear_screen();
        ui.print_header(mem.as_ref(), elevated);

        println!("  {}", ui.bold("Выберите действие:"));
        println!("   1  {}", ui.bold("Очистить RAM"));
        println!(
            "      {}",
            ui.dim(&format!(
                "активно шагов: {} · standby: {}",
                settings.active_steps(),
                settings.purge_standby.label_ru()
            ))
        );
        println!("   2  Состояние памяти (подробно)");
        println!("   3  Топ процессов по памяти");
        println!("   4  Топ программ (группировка по имени)");
        println!(
            "   5  Авто-мониторинг (watch) {}",
            ui.dim(&format!(
                "(порог {}%, каждые {} с)",
                settings.auto_threshold_percent, settings.auto_interval_secs
            ))
        );
        println!("   6  Настройки, пресеты и исключения");
        println!(
            "   7  История очисток {}",
            ui.dim(&format!("(за сессию: {})", history.len()))
        );
        if !elevated {
            println!("   8  Перезапустить от имени администратора");
        }
        println!("   0  Выход");
        println!();

        let Some(choice) = prompt(ui, "Ваш выбор") else {
            return 0;
        };

        match choice.as_str() {
            "1" => do_clear(ui, settings, history, elevated),
            "2" => match sys::memory_status() {
                Some(m) => {
                    let perf = sys::performance_info();
                    ui.show_status(&m, perf.as_ref(), elevated, true);
                }
                None => {
                    ui.warn("Не удалось получить сведения о памяти.");
                    ui.pause();
                }
            },
            "3" => {
                let _ = sys::enable_privilege("SeDebugPrivilege");
                let processes = sys::process_list();
                ui.show_top_processes(&processes, 15, false, elevated, true);
            }
            "4" => {
                let _ = sys::enable_privilege("SeDebugPrivilege");
                let processes = sys::process_list();
                ui.show_top_processes(&processes, 15, true, elevated, true);
            }
            "5" => {
                let _ = watch_loop(ui, settings, elevated, false);
            }
            "6" => settings_menu(ui, settings, elevated),
            "7" => ui.show_history(history, elevated),
            "8" if !elevated => match sys::relaunch_elevated("") {
                Ok(()) => return 0,
                Err(e) => {
                    ui.warn(&format!("Не удалось перезапустить программу: {e}"));
                    ui.pause();
                }
            },
            "0" | "q" | "exit" | "выход" => return 0,
            "" => continue,
            _ => {
                ui.warn("Такого пункта нет. Введите число от 0 до 8.");
                ui.pause();
            }
        }
    }
}

fn do_clear(
    ui: &Ui,
    settings: &Settings,
    history: &mut Vec<HistoryEntry>,
    elevated: bool,
) {
    if !elevated && settings.requires_elevation() {
        println!();
        let relaunch = ui.ask_yes_no(
            "Для полной очистки нужны права администратора. Перезапустить с текущими настройками?",
            true,
        );
        if relaunch {
            let flags = settings.to_cli_args_string();
            let args = if flags.is_empty() {
                "--elevated-clean".to_string()
            } else {
                format!("--elevated-clean {flags}")
            };
            match sys::relaunch_elevated(&args) {
                Ok(()) => std::process::exit(0),
                Err(e) => {
                    ui.warn(&format!("Не удалось перезапустить программу: {e}"));
                    println!("  Выполняю очистку в ограниченном режиме...");
                }
            }
        }
    }

    let report = perform_cleanup(settings, elevated);
    history.push(make_history_entry(history.len() + 1, &report));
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
            "2" => settings.use_kernel_trim = !settings.use_kernel_trim,
            "3" => settings.purge_standby = settings.purge_standby.next(),
            "4" => settings.clear_file_cache = !settings.clear_file_cache,
            "5" => settings.flush_modified_list = !settings.flush_modified_list,
            "6" => exclusions_menu(ui, settings, elevated),
            "7" => {
                let keep = settings.exclusions.clone();
                let thr = settings.auto_threshold_percent;
                let intv = settings.auto_interval_secs;
                *settings = Settings::preset_safe();
                settings.exclusions = keep;
                settings.auto_threshold_percent = thr;
                settings.auto_interval_secs = intv;
            }
            "8" => {
                let keep = settings.exclusions.clone();
                let thr = settings.auto_threshold_percent;
                let intv = settings.auto_interval_secs;
                *settings = Settings::preset_max();
                settings.exclusions = keep;
                settings.auto_threshold_percent = thr;
                settings.auto_interval_secs = intv;
            }
            "9" => {
                let keep = settings.exclusions.clone();
                let thr = settings.auto_threshold_percent;
                let intv = settings.auto_interval_secs;
                *settings = Settings::preset_game();
                settings.exclusions = keep;
                settings.auto_threshold_percent = thr;
                settings.auto_interval_secs = intv;
            }
            "s" | "S" | "ы" => {
                match settings.save() {
                    Ok(path) => ui.ok(&format!("Сохранено в {}", path.display())),
                    Err(e) => ui.err(&e),
                }
                ui.pause();
            }
            "0" | "q" => return,
            "" => continue,
            _ => {
                ui.warn("Неизвестный пункт. Введите 0–9 или s.");
                ui.pause();
            }
        }
    }
}

fn exclusions_menu(ui: &Ui, settings: &mut Settings, elevated: bool) {
    loop {
        let mem = sys::memory_status();
        ui.clear_screen();
        ui.print_header(mem.as_ref(), elevated);

        println!("  {}", ui.bold("Список исключений (не трогаются при поштучном trim)"));
        println!("  {}", ui.dim(&"─".repeat(66)));
        println!();

        if settings.exclusions.is_empty() {
            println!("  {}", ui.dim("Список пуст."));
        } else {
            for (i, proc_name) in settings.exclusions.iter().enumerate() {
                println!("   {}  {proc_name}", i + 1);
            }
        }
        println!();
        println!("  {}", ui.dim("a — добавить процесс   d — удалить по номеру   0 — назад"));
        println!();

        let Some(choice) = prompt(ui, "Действие") else {
            return;
        };

        match choice.as_str() {
            "a" | "A" | "ф" => {
                if let Some(name) = prompt(ui, "Имя процесса (например chrome.exe)") {
                    if settings.add_exclusion(&name) {
                        ui.ok(&format!("Добавлено: {}", name.trim().to_ascii_lowercase()));
                    } else {
                        ui.warn("Пустое имя или процесс уже в списке.");
                    }
                    ui.pause();
                }
            }
            "d" | "D" | "в" => {
                if let Some(num_str) = prompt(ui, "Номер для удаления") {
                    match num_str.parse::<usize>() {
                        Ok(n) if n >= 1 => match settings.remove_exclusion(n - 1) {
                            Some(removed) => ui.ok(&format!("Удалено: {removed}")),
                            None => ui.warn("Нет элемента с таким номером."),
                        },
                        _ => ui.warn("Введите корректный номер."),
                    }
                    ui.pause();
                }
            }
            "0" | "q" => return,
            "" => continue,
            _ => {
                ui.warn("Введите a, d или 0.");
                ui.pause();
            }
        }
    }
}

fn cli_clear(ui: &Ui, settings: &mut Settings, args: &[String]) -> i32 {
    let mut quiet = false;
    let mut pass = Vec::new();
    for a in args {
        if a == "--quiet" || a == "-q" {
            quiet = true;
        } else {
            pass.push(a.clone());
        }
    }
    if let Err(e) = settings.apply_flags(&pass) {
        eprintln!("Ошибка аргументов: {e}");
        return 2;
    }

    let elevated = sys::is_elevated();
    let report = perform_cleanup(settings, elevated);
    if quiet {
        println!(
            "{} -> {} ({})",
            fmt_gb(report.before.avail_phys),
            fmt_gb(report.after.avail_phys),
            signed_bytes(report.freed_bytes())
        );
    } else {
        ui.show_clean_report(&report, elevated, false);
    }
    exit_code_for(&report)
}

fn cli_status(ui: &Ui) -> i32 {
    match sys::memory_status() {
        Some(m) => {
            let perf = sys::performance_info();
            ui.show_status(&m, perf.as_ref(), sys::is_elevated(), false);
            0
        }
        None => {
            eprintln!("Не удалось получить сведения о памяти.");
            1
        }
    }
}

fn cli_top(ui: &Ui, args: &[String]) -> i32 {
    let mut limit: usize = 15;
    let mut grouped = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--group" | "-g" => grouped = true,
            "--limit" | "-n" => {
                i += 1;
                let Some(val) = args.get(i) else {
                    eprintln!("Для --limit нужно число.");
                    return 2;
                };
                match val.parse::<usize>() {
                    Ok(n) if n >= 1 => limit = n.min(200),
                    _ => {
                        eprintln!("Некорректный --limit: {val}");
                        return 2;
                    }
                }
            }
            other => {
                eprintln!("Неизвестный флаг для top: {other}");
                return 2;
            }
        }
        i += 1;
    }

    let _ = sys::enable_privilege("SeDebugPrivilege");
    let processes = sys::process_list();
    if processes.is_empty() {
        eprintln!("Не удалось получить список процессов.");
        return 1;
    }
    ui.show_top_processes(&processes, limit, grouped, sys::is_elevated(), false);
    0
}

fn cli_watch(ui: &Ui, settings: &mut Settings, args: &[String]) -> i32 {
    let mut dry_run = false;
    let mut pass = Vec::new();
    for a in args {
        if a == "--dry-run" {
            dry_run = true;
        } else {
            pass.push(a.clone());
        }
    }
    if let Err(e) = settings.apply_flags(&pass) {
        eprintln!("Ошибка аргументов: {e}");
        return 2;
    }
    watch_loop(ui, settings, sys::is_elevated(), dry_run)
}

fn watch_loop(ui: &Ui, settings: &Settings, elevated: bool, dry_run: bool) -> i32 {
    let threshold = settings.auto_threshold_percent;
    let interval = Duration::from_secs(settings.auto_interval_secs);
    let cooldown = Duration::from_secs(60);
    let mut last_clean: Option<Instant> = None;

    println!();
    println!(
        "  {}  {}",
        ui.bold("Авто-мониторинг запущен"),
        ui.dim(&format!(
            "(порог {threshold}%, интервал {} с{} · Ctrl+C для выхода)",
            settings.auto_interval_secs,
            if dry_run { ", dry-run" } else { "" }
        ))
    );
    println!("  {}", ui.dim(&"─".repeat(66)));

    let mut tick = 0u64;
    loop {
        tick += 1;
        if let Some(m) = sys::memory_status() {
            let bar = ui.memory_bar(m.load_percent, 16);
            println!(
                "  #{tick:<4} {bar} {:>3}%  занято {} / свободно {}",
                m.load_percent,
                fmt_gb(m.used_phys()),
                fmt_gb(m.avail_phys)
            );

            let cooled_down = last_clean
                .map(|t| t.elapsed() >= cooldown)
                .unwrap_or(true);

            if m.load_percent >= threshold && cooled_down {
                if dry_run {
                    println!(
                        "        {}",
                        ui.yellow("порог превышен (dry-run — очистка не выполняется)")
                    );
                } else {
                    let report = perform_cleanup(settings, elevated);
                    println!(
                        "        {} {} -> {} ({} за {})",
                        ui.green("очистка выполнена:"),
                        fmt_gb(report.before.used_phys()),
                        fmt_gb(report.after.used_phys()),
                        signed_bytes(report.freed_bytes()),
                        fmt_duration(report.elapsed)
                    );
                }
                last_clean = Some(Instant::now());
            }
        } else {
            ui.warn("Не удалось получить сведения о памяти.");
        }

        let _ = io::stdout().flush();
        std::thread::sleep(interval);
    }
}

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

fn print_help() {
    println!(
        "\
RAM Restore {VERSION} — очистка и мониторинг оперативной памяти Windows

Команды:
  ramrestore                  интерактивное меню
  ramrestore clear [флаги]    очистить память один раз и выйти
  ramrestore status           подробное состояние памяти, кэша и пулов ядра
  ramrestore top [флаги]      топ процессов (--limit N, --group)
  ramrestore watch [флаги]    авто-очистка по порогу (--threshold N, --interval N, --dry-run)
  ramrestore --help           эта справка
  ramrestore --version        версия программы

Флаги для clear / watch:
  --preset safe|max|game      выбрать готовый пресет
  --standby off|low|full      режим очистки standby list
  --no-trim                   не очищать рабочие наборы процессов
  --kernel-trim               очистить рабочие наборы командой ядра (быстро, без исключений)
  --no-cache                  не минимизировать кэш системных файлов
  --flush-modified            сбросить modified list на диск перед очисткой
  --exclude a.exe,b.exe       не трогать указанные процессы при поштучной очистке
  --quiet                     краткий вывод (удобно для скриптов и Планировщика задач)"
    );
}
