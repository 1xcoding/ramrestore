# RAM Restore 0.2

Консольная утилита для очистки и мониторинга оперативной памяти Windows 10/11 на чистом Rust (без внешних зависимостей — только `kernel32`, `advapi32`, `ntdll`, `shell32`).

## Что нового в 0.2

- **Настройки сохраняются в `config.ini`** (`%APPDATA%\ramrestore\config.ini`) и **корректно передаются при UAC-перезапуске** (`--elevated-clean` больше не сбрасывает выбранные шаги).
- **Режимы standby list**: `off`, `low` (мягкая очистка низкоприоритетных страниц без заметного лага) и `full`.
- **Опциональный сброс modified list** (`--flush-modified`) и **команда ядра для рабочих наборов** (`--kernel-trim`).
- **Список исключений процессов** (`--exclude chrome.exe,discord.exe` или через меню).
- **Готовые пресеты**: `safe` (мягкий), `max` (стандартный), `game` (агрессивный перед тяжёлой задачей).
- **Авто-мониторинг (`watch`)** с порогом загрузки, интервалом, cooldown 60 сек. и режимом `--dry-run`.
- **Расширенная телеметрия (`status`)** через `K32GetPerformanceInfo`: системный кэш, Commit/Peak, пулы ядра (paged/nonpaged), количество процессов, потоков и дескрипторов.
- **Группировка процессов (`top --group`)** + столбец приватного `Commit` и исправленный счётчик показанных строк.
- **Локализованные тексты ошибок Win32** через `FormatMessageW` и понятные расшифровки кодов `NTSTATUS`.
- **История очисток** за текущую интерактивную сессию и компактный `[profile.release]`.

## Шаги очистки

| Шаг | API | Права |
|-----|-----|-------|
| Кэш системных файлов | `SetSystemFileCacheSize(-1, -1)` | Администратор |
| Modified list (опционально) | `NtSetSystemInformation(MemoryFlushModifiedList)` | Администратор |
| Рабочие наборы процессов | `K32EmptyWorkingSet` (с исключениями) или `MemoryEmptyWorkingSets` | Поштучно — всегда для своих процессов, ядро — администратор |
| Standby list | `MemoryPurgeLowPriorityStandbyList` / `MemoryPurgeStandbyList` | Администратор |

## Команды CLI

```text
ramrestore                          интерактивное меню
ramrestore clear                    очистка с настройками из config.ini
ramrestore clear --preset safe      мягкая очистка (low-priority standby)
ramrestore clear --preset game      агрессивная очистка (с modified list и kernel trim)
ramrestore clear --exclude dwm.exe,discord.exe
ramrestore clear --quiet            одна строка для скриптов и Планировщика задач
ramrestore status                   подробная сводка памяти и ядра
ramrestore top --group --limit 20   топ программ с группировкой по имени
ramrestore watch --threshold 85 --interval 30
ramrestore watch --dry-run          проверка порога без очистки
ramrestore --help
ramrestore --version
```

## Сборка

Нужен Rust (edition 2024) и Windows 10/11:

```bash
cargo build --release
cargo test
```

Готовый файл: `target\release\ramrestore.exe`.

## Структура проекта

- `src/main.rs` — меню, CLI-парсер, watch-режим, UAC с пробросом флагов;
- `src/config.rs` — настройки, пресеты, исключения, INI и сериализация флагов;
- `src/sys.rs` — FFI-обёртки Win32/NT API, `PerformanceInfo`, `FormatMessageW`;
- `src/clean.rs` — сценарий очистки, дельты памяти/кэша и история сессии;
- `src/ui.rs` — цвета, таблицы, расширенный статус, отчёт и меню настроек.
