//! Настройки очистки, пресеты, список исключений и сохранение в config.ini.

use std::fs;
use std::path::{Path, PathBuf};

/// Режим очистки списка ожидания (standby list).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StandbyMode {
    Off,
    /// Мягкая очистка: сбрасывает только страницы с низким приоритетом.
    LowPriority,
    /// Полная очистка standby list.
    Full,
}

impl StandbyMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::LowPriority => "low",
            Self::Full => "full",
        }
    }

    pub fn label_ru(self) -> &'static str {
        match self {
            Self::Off => "выключено",
            Self::LowPriority => "мягкий (low-priority)",
            Self::Full => "полный",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" | "0" | "none" | "выкл" => Some(Self::Off),
            "low" | "low-priority" | "lowpriority" | "soft" | "мягкий" => Some(Self::LowPriority),
            "full" | "1" | "all" | "полный" => Some(Self::Full),
            _ => None,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::LowPriority,
            Self::LowPriority => Self::Full,
            Self::Full => Self::Off,
        }
    }

    pub fn is_enabled(self) -> bool {
        !matches!(self, Self::Off)
    }
}

#[derive(Clone, Debug)]
pub struct Settings {
    /// Вытеснять рабочие наборы процессов.
    pub trim_working_sets: bool,
    /// Использовать системную команду NtSetSystemInformation(MemoryEmptyWorkingSets)
    /// вместо поштучного K32EmptyWorkingSet (быстрее, но без учёта исключений).
    pub use_kernel_trim: bool,
    /// Минимизировать кэш системных файлов (требуется администратор).
    pub clear_file_cache: bool,
    /// Сбросить список изменённых страниц (modified list) на диск (требуется администратор).
    pub flush_modified_list: bool,
    /// Режим очистки списка ожидания (standby list) (требуется администратор).
    pub purge_standby: StandbyMode,
    /// Процессы (по имени exe, без учёта регистра), которые не трогаем при поштучной очистке.
    pub exclusions: Vec<String>,
    /// Порог загрузки памяти (%) для авто-мониторинга (watch).
    pub auto_threshold_percent: u32,
    /// Интервал проверки (сек.) в режиме watch.
    pub auto_interval_secs: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            trim_working_sets: true,
            use_kernel_trim: false,
            clear_file_cache: true,
            flush_modified_list: false,
            purge_standby: StandbyMode::Full,
            exclusions: Vec::new(),
            auto_threshold_percent: 85,
            auto_interval_secs: 30,
        }
    }
}

impl Settings {
    /// Быстрая и мягкая очистка без агрессивного сброса кэша файлов и modified list.
    pub fn preset_safe() -> Self {
        Self {
            trim_working_sets: true,
            use_kernel_trim: false,
            clear_file_cache: false,
            flush_modified_list: false,
            purge_standby: StandbyMode::LowPriority,
            ..Self::default()
        }
    }

    /// Стандартная максимальная очистка.
    pub fn preset_max() -> Self {
        Self::default()
    }

    /// Агрессивная очистка перед тяжёлой задачей (игра, рендер, ВМ).
    pub fn preset_game() -> Self {
        Self {
            trim_working_sets: true,
            use_kernel_trim: true,
            clear_file_cache: true,
            flush_modified_list: true,
            purge_standby: StandbyMode::Full,
            ..Self::default()
        }
    }

    pub fn requires_elevation(&self) -> bool {
        self.clear_file_cache
            || self.flush_modified_list
            || self.purge_standby.is_enabled()
            || self.use_kernel_trim
    }

    pub fn active_steps(&self) -> usize {
        usize::from(self.clear_file_cache)
            + usize::from(self.flush_modified_list)
            + usize::from(self.trim_working_sets)
            + usize::from(self.purge_standby.is_enabled())
    }

    pub fn is_excluded(&self, name: &str) -> bool {
        let lower = name.to_ascii_lowercase();
        self.exclusions.iter().any(|e| {
            let ex = e.trim().to_ascii_lowercase();
            !ex.is_empty() && (lower == ex || lower == format!("{ex}.exe"))
        })
    }

    pub fn add_exclusion(&mut self, name: &str) -> bool {
        let clean = name.trim().to_ascii_lowercase();
        if clean.is_empty() || self.exclusions.iter().any(|e| e.to_ascii_lowercase() == clean) {
            return false;
        }
        self.exclusions.push(clean);
        true
    }

    pub fn remove_exclusion(&mut self, index: usize) -> Option<String> {
        if index < self.exclusions.len() {
            Some(self.exclusions.remove(index))
        } else {
            None
        }
    }

    /// Сериализует настройки в аргументы командной строки, чтобы передать их
    /// при перезапуске через UAC (`--elevated-clean`).
    pub fn to_cli_args(&self) -> Vec<String> {
        let mut args = Vec::new();
        if !self.trim_working_sets {
            args.push("--no-trim".to_string());
        }
        if self.use_kernel_trim {
            args.push("--kernel-trim".to_string());
        }
        if !self.clear_file_cache {
            args.push("--no-cache".to_string());
        }
        if self.flush_modified_list {
            args.push("--flush-modified".to_string());
        }
        args.push("--standby".to_string());
        args.push(self.purge_standby.as_str().to_string());
        if !self.exclusions.is_empty() {
            args.push("--exclude".to_string());
            args.push(self.exclusions.join(","));
        }
        args
    }

    /// Формирует безопасную строку аргументов для ShellExecuteW (с кавычками при пробелах).
    pub fn to_cli_args_string(&self) -> String {
        self.to_cli_args()
            .into_iter()
            .map(|a| {
                if a.contains(' ') || a.contains('\t') {
                    format!("\"{}\"", a.replace('"', ""))
                } else {
                    a
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Применяет флаги командной строки к текущим настройкам.
    /// Возвращает оставшиеся/нераспознанные аргументы.
    pub fn apply_flags(&mut self, args: &[String]) -> Result<(), String> {
        let mut i = 0;
        while i < args.len() {
            match args[i].as_str() {
                "--no-trim" => self.trim_working_sets = false,
                "--trim" => self.trim_working_sets = true,
                "--kernel-trim" => self.use_kernel_trim = true,
                "--no-kernel-trim" => self.use_kernel_trim = false,
                "--no-cache" => self.clear_file_cache = false,
                "--cache" => self.clear_file_cache = true,
                "--flush-modified" => self.flush_modified_list = true,
                "--no-flush-modified" => self.flush_modified_list = false,
                "--no-standby" => self.purge_standby = StandbyMode::Off,
                "--standby" => {
                    i += 1;
                    let val = args
                        .get(i)
                        .ok_or_else(|| "Для --standby нужно значение: off | low | full".to_string())?;
                    self.purge_standby = StandbyMode::parse(val)
                        .ok_or_else(|| format!("Неизвестный режим --standby: {val} (ожидалось off | low | full)"))?;
                }
                "--preset" => {
                    i += 1;
                    let val = args
                        .get(i)
                        .ok_or_else(|| "Для --preset нужно значение: safe | max | game".to_string())?;
                    let keep_excl = self.exclusions.clone();
                    let keep_thr = self.auto_threshold_percent;
                    let keep_int = self.auto_interval_secs;
                    *self = match val.to_ascii_lowercase().as_str() {
                        "safe" | "soft" | "fast" => Self::preset_safe(),
                        "max" | "default" | "full" => Self::preset_max(),
                        "game" | "gaming" | "aggressive" => Self::preset_game(),
                        _ => return Err(format!("Неизвестный пресет: {val} (ожидалось safe | max | game)")),
                    };
                    self.exclusions = keep_excl;
                    self.auto_threshold_percent = keep_thr;
                    self.auto_interval_secs = keep_int;
                }
                "--exclude" => {
                    i += 1;
                    let val = args
                        .get(i)
                        .ok_or_else(|| "Для --exclude нужен список процессов через запятую".to_string())?;
                    for part in val.split(',') {
                        self.add_exclusion(part);
                    }
                }
                "--threshold" => {
                    i += 1;
                    let val = args
                        .get(i)
                        .ok_or_else(|| "Для --threshold нужно число от 10 до 99".to_string())?;
                    let num: u32 = val
                        .parse()
                        .map_err(|_| format!("Некорректный порог --threshold: {val}"))?;
                    if !(10..=99).contains(&num) {
                        return Err("Значение --threshold должно быть в диапазоне 10..99".to_string());
                    }
                    self.auto_threshold_percent = num;
                }
                "--interval" => {
                    i += 1;
                    let val = args
                        .get(i)
                        .ok_or_else(|| "Для --interval нужно число секунд >= 5".to_string())?;
                    let num: u64 = val
                        .parse()
                        .map_err(|_| format!("Некорректный интервал --interval: {val}"))?;
                    if num < 5 {
                        return Err("Значение --interval должно быть не меньше 5 секунд".to_string());
                    }
                    self.auto_interval_secs = num;
                }
                other => {
                    return Err(format!("Неизвестный флаг: {other}"));
                }
            }
            i += 1;
        }
        Ok(())
    }

    pub fn config_path() -> Option<PathBuf> {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return Some(PathBuf::from(appdata).join("ramrestore").join("config.ini"));
        }
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|dir| dir.join("ramrestore.ini")))
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        Self::load_from(&path)
    }

    pub fn load_from(path: &Path) -> Self {
        let Ok(content) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut s = Self::default();
        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            let Some((key, val)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim().to_ascii_lowercase();
            let val = val.trim();
            match key.as_str() {
                "trim_working_sets" => {
                    if let Some(b) = parse_bool(val) {
                        s.trim_working_sets = b;
                    }
                }
                "use_kernel_trim" => {
                    if let Some(b) = parse_bool(val) {
                        s.use_kernel_trim = b;
                    }
                }
                "clear_file_cache" => {
                    if let Some(b) = parse_bool(val) {
                        s.clear_file_cache = b;
                    }
                }
                "flush_modified_list" => {
                    if let Some(b) = parse_bool(val) {
                        s.flush_modified_list = b;
                    }
                }
                "purge_standby" => {
                    if let Some(mode) = StandbyMode::parse(val) {
                        s.purge_standby = mode;
                    }
                }
                "exclusions" => {
                    s.exclusions.clear();
                    for item in val.split(',') {
                        s.add_exclusion(item);
                    }
                }
                "auto_threshold_percent" => {
                    if let Ok(n) = val.parse::<u32>()
                        && (10..=99).contains(&n)
                    {
                        s.auto_threshold_percent = n;
                    }
                }
                "auto_interval_secs" => {
                    if let Ok(n) = val.parse::<u64>()
                        && n >= 5
                    {
                        s.auto_interval_secs = n;
                    }
                }
                _ => {}
            }
        }
        s
    }

    pub fn save(&self) -> Result<PathBuf, String> {
        let path = Self::config_path()
            .ok_or_else(|| "Не удалось определить путь для файла настроек".to_string())?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Не удалось создать папку настроек: {e}"))?;
        }
        let content = self.serialize_ini();
        fs::write(&path, content)
            .map_err(|e| format!("Не удалось сохранить настройки: {e}"))?;
        Ok(path)
    }

    fn serialize_ini(&self) -> String {
        format!(
            "# Конфигурация RAM Restore\n\
             trim_working_sets = {}\n\
             use_kernel_trim = {}\n\
             clear_file_cache = {}\n\
             flush_modified_list = {}\n\
             purge_standby = {}\n\
             exclusions = {}\n\
             auto_threshold_percent = {}\n\
             auto_interval_secs = {}\n",
            self.trim_working_sets,
            self.use_kernel_trim,
            self.clear_file_cache,
            self.flush_modified_list,
            self.purge_standby.as_str(),
            self.exclusions.join(", "),
            self.auto_threshold_percent,
            self.auto_interval_secs,
        )
    }
}

fn parse_bool(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" | "да" => Some(true),
        "false" | "0" | "no" | "off" | "нет" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standby_mode_roundtrip() {
        for mode in [StandbyMode::Off, StandbyMode::LowPriority, StandbyMode::Full] {
            assert_eq!(StandbyMode::parse(mode.as_str()), Some(mode));
        }
    }

    #[test]
    fn exclusions_match_with_or_without_exe() {
        let mut s = Settings::default();
        assert!(s.add_exclusion("Chrome"));
        assert!(!s.add_exclusion("chrome"));
        assert!(s.is_excluded("chrome.exe"));
        assert!(s.is_excluded("CHROME"));
        assert!(!s.is_excluded("firefox.exe"));
    }

    #[test]
    fn cli_args_preserve_settings() {
        let mut s = Settings {
            trim_working_sets: false,
            use_kernel_trim: true,
            clear_file_cache: false,
            flush_modified_list: true,
            purge_standby: StandbyMode::LowPriority,
            exclusions: vec!["dwm.exe".to_string(), "discord.exe".to_string()],
            auto_threshold_percent: 80,
            auto_interval_secs: 20,
        };
        let args = s.to_cli_args();
        let mut restored = Settings::default();
        restored.apply_flags(&args).unwrap();
        assert_eq!(restored.trim_working_sets, s.trim_working_sets);
        assert_eq!(restored.use_kernel_trim, s.use_kernel_trim);
        assert_eq!(restored.clear_file_cache, s.clear_file_cache);
        assert_eq!(restored.flush_modified_list, s.flush_modified_list);
        assert_eq!(restored.purge_standby, s.purge_standby);
        assert_eq!(restored.exclusions, s.exclusions);
        // Повторное добавление дубля не должно ломать список
        s.add_exclusion("dwm.exe");
        assert_eq!(s.exclusions.len(), 2);
    }

    #[test]
    fn preset_counts_active_steps() {
        assert_eq!(Settings::preset_safe().active_steps(), 2);
        assert_eq!(Settings::preset_max().active_steps(), 3);
        assert_eq!(Settings::preset_game().active_steps(), 4);
    }
}
