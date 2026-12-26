//! Тонкая безопасная обёртка над Win32 API для работы с памятью и процессами.
//! Используются документированные функции kernel32/advapi32/shell32, а также
//! NtSetSystemInformation(SystemMemoryListInformation) — стандартный системный
//! способ управления standby / modified list и рабочими наборами на Windows 10/11.

#![allow(non_snake_case, clippy::upper_case_acronyms)]

use std::ffi::{OsStr, c_void};
use std::os::windows::ffi::OsStrExt;

pub type Handle = *mut c_void;
pub type Bool = i32;
pub type NtStatus = i32;

const INVALID_HANDLE_VALUE: Handle = -1isize as Handle;
const ERROR_NOT_ALL_ASSIGNED: u32 = 1300;

// --- Права доступа к процессам ---
const PROCESS_QUERY_INFORMATION: u32 = 0x0400;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const PROCESS_SET_QUOTA: u32 = 0x0100;
const PROCESS_VM_READ: u32 = 0x0010;

// --- Токен ---
const TOKEN_QUERY: u32 = 0x0008;
const TOKEN_ADJUST_PRIVILEGES: u32 = 0x0020;
const TOKEN_ELEVATION: u32 = 20;
const SE_PRIVILEGE_ENABLED: u32 = 0x00000002;

// --- Снимок процессов ---
const TH32CS_SNAPPROCESS: u32 = 0x00000002;

// --- Системная информация о памяти ---
const SYSTEM_MEMORY_LIST_INFORMATION: u32 = 0x50;
pub const MEMORY_EMPTY_WORKING_SETS: u32 = 2;
pub const MEMORY_FLUSH_MODIFIED_LIST: u32 = 3;
pub const MEMORY_PURGE_STANDBY_LIST: u32 = 4;
pub const MEMORY_PURGE_LOW_PRIORITY_STANDBY_LIST: u32 = 5;

// --- FormatMessageW ---
const FORMAT_MESSAGE_ALLOCATE_BUFFER: u32 = 0x00000100;
const FORMAT_MESSAGE_FROM_SYSTEM: u32 = 0x00001000;
const FORMAT_MESSAGE_IGNORE_INSERTS: u32 = 0x00000200;

// --- Консоль ---
const STD_OUTPUT_HANDLE: u32 = 0xFFFFFFF5; // (DWORD)-11
const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;

// --- ShellExecuteW ---
const SW_SHOWNORMAL: i32 = 1;

#[repr(C)]
struct MemoryStatusEx {
    dwLength: u32,
    dwMemoryLoad: u32,
    ullTotalPhys: u64,
    ullAvailPhys: u64,
    ullTotalPageFile: u64,
    ullAvailPageFile: u64,
    ullTotalVirtual: u64,
    ullAvailVirtual: u64,
    ullAvailExtendedVirtual: u64,
}

#[repr(C)]
struct PerformanceInformation {
    cb: u32,
    CommitTotal: usize,
    CommitLimit: usize,
    CommitPeak: usize,
    PhysicalTotal: usize,
    PhysicalAvailable: usize,
    SystemCache: usize,
    KernelTotal: usize,
    KernelPaged: usize,
    KernelNonpaged: usize,
    PageSize: usize,
    HandleCount: u32,
    ProcessCount: u32,
    ThreadCount: u32,
}

#[repr(C)]
struct ProcessEntry32W {
    dwSize: u32,
    cntUsage: u32,
    th32ProcessID: u32,
    th32DefaultHeapID: usize,
    th32ModuleID: u32,
    cntThreads: u32,
    th32ParentProcessID: u32,
    pcPriClassBase: i32,
    dwFlags: u32,
    szExeFile: [u16; 260],
}

#[repr(C)]
struct ProcessMemoryCounters {
    cb: u32,
    PageFaultCount: u32,
    PeakWorkingSetSize: usize,
    WorkingSetSize: usize,
    QuotaPeakPagedPoolUsage: usize,
    QuotaPagedPoolUsage: usize,
    QuotaPeakNonPagedPoolUsage: usize,
    QuotaNonPagedPoolUsage: usize,
    PagefileUsage: usize,
    PeakPagefileUsage: usize,
}

#[repr(C)]
struct Luid {
    LowPart: u32,
    HighPart: i32,
}

#[repr(C)]
struct LuidAndAttributes {
    Luid: Luid,
    Attributes: u32,
}

#[repr(C)]
struct TokenPrivileges {
    PrivilegeCount: u32,
    Privileges: [LuidAndAttributes; 1],
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> Handle;
    fn CloseHandle(hObject: Handle) -> Bool;
    fn GetLastError() -> u32;
    fn LocalFree(hMem: *mut c_void) -> *mut c_void;
    fn GlobalMemoryStatusEx(lpBuffer: *mut MemoryStatusEx) -> Bool;
    fn K32GetPerformanceInfo(
        pPerformanceInformation: *mut PerformanceInformation,
        cb: u32,
    ) -> Bool;
    fn CreateToolhelp32Snapshot(dwFlags: u32, th32ProcessID: u32) -> Handle;
    fn Process32FirstW(hSnapshot: Handle, lppe: *mut ProcessEntry32W) -> Bool;
    fn Process32NextW(hSnapshot: Handle, lppe: *mut ProcessEntry32W) -> Bool;
    fn OpenProcess(dwDesiredAccess: u32, bInheritHandle: Bool, dwProcessId: u32) -> Handle;
    fn K32EmptyWorkingSet(hProcess: Handle) -> Bool;
    fn K32GetProcessMemoryInfo(
        process: Handle,
        ppsmemCounters: *mut ProcessMemoryCounters,
        cb: u32,
    ) -> Bool;
    fn SetSystemFileCacheSize(
        minimum_file_cache_size: usize,
        maximum_file_cache_size: usize,
        flags: u32,
    ) -> Bool;
    fn FormatMessageW(
        dwFlags: u32,
        lpSource: *const c_void,
        dwMessageId: u32,
        dwLanguageId: u32,
        lpBuffer: *mut c_void,
        nSize: u32,
        Arguments: *const c_void,
    ) -> u32;
    fn GetStdHandle(nStdHandle: u32) -> Handle;
    fn GetConsoleMode(hConsoleHandle: Handle, lpMode: *mut u32) -> Bool;
    fn SetConsoleMode(hConsoleHandle: Handle, dwMode: u32) -> Bool;
    fn SetConsoleOutputCP(wCodePageID: u32) -> Bool;
    fn SetConsoleCP(wCodePageID: u32) -> Bool;
    fn SetConsoleTitleW(lpConsoleTitle: *const u16) -> Bool;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(
        process_handle: Handle,
        desired_access: u32,
        token_handle: *mut Handle,
    ) -> Bool;
    fn GetTokenInformation(
        token_handle: Handle,
        token_information_class: u32,
        token_information: *mut c_void,
        token_information_length: u32,
        return_length: *mut u32,
    ) -> Bool;
    fn LookupPrivilegeValueW(
        lpSystemName: *const u16,
        lpName: *const u16,
        lpLuid: *mut Luid,
    ) -> Bool;
    fn AdjustTokenPrivileges(
        token_handle: Handle,
        disable_all_privileges: Bool,
        new_state: *const TokenPrivileges,
        buffer_length: u32,
        previous_state: *mut TokenPrivileges,
        return_length: *mut u32,
    ) -> Bool;
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtSetSystemInformation(
        system_information_class: u32,
        system_information: *mut c_void,
        system_information_length: u32,
    ) -> NtStatus;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn ShellExecuteW(
        hwnd: *mut c_void,
        lpOperation: *const u16,
        lpFile: *const u16,
        lpParameters: *const u16,
        lpDirectory: *const u16,
        nShowCmd: i32,
    ) -> *mut c_void;
}

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Снимок состояния физической памяти.
#[derive(Clone, Copy, Debug, Default)]
pub struct MemoryStatus {
    pub total_phys: u64,
    pub avail_phys: u64,
    pub total_page_file: u64,
    pub avail_page_file: u64,
    pub load_percent: u32,
}

impl MemoryStatus {
    pub fn used_phys(&self) -> u64 {
        self.total_phys.saturating_sub(self.avail_phys)
    }
}

/// Расширенная телеметрия памяти и ядра из K32GetPerformanceInfo.
#[derive(Clone, Copy, Debug, Default)]
pub struct PerfInfo {
    pub commit_total: u64,
    pub commit_limit: u64,
    pub commit_peak: u64,
    pub system_cache: u64,
    pub kernel_total: u64,
    pub kernel_paged: u64,
    pub kernel_nonpaged: u64,
    pub handle_count: u32,
    pub process_count: u32,
    pub thread_count: u32,
}

/// Возвращает текущее состояние физической памяти.
pub fn memory_status() -> Option<MemoryStatus> {
    let mut s = MemoryStatusEx {
        dwLength: std::mem::size_of::<MemoryStatusEx>() as u32,
        dwMemoryLoad: 0,
        ullTotalPhys: 0,
        ullAvailPhys: 0,
        ullTotalPageFile: 0,
        ullAvailPageFile: 0,
        ullTotalVirtual: 0,
        ullAvailVirtual: 0,
        ullAvailExtendedVirtual: 0,
    };
    let ok = unsafe { GlobalMemoryStatusEx(&mut s) };
    if ok == 0 {
        return None;
    }
    Some(MemoryStatus {
        total_phys: s.ullTotalPhys,
        avail_phys: s.ullAvailPhys,
        total_page_file: s.ullTotalPageFile,
        avail_page_file: s.ullAvailPageFile,
        load_percent: s.dwMemoryLoad,
    })
}

/// Возвращает расширенные сведения о памяти, кэше и пулах ядра.
pub fn performance_info() -> Option<PerfInfo> {
    let mut p = PerformanceInformation {
        cb: std::mem::size_of::<PerformanceInformation>() as u32,
        CommitTotal: 0,
        CommitLimit: 0,
        CommitPeak: 0,
        PhysicalTotal: 0,
        PhysicalAvailable: 0,
        SystemCache: 0,
        KernelTotal: 0,
        KernelPaged: 0,
        KernelNonpaged: 0,
        PageSize: 0,
        HandleCount: 0,
        ProcessCount: 0,
        ThreadCount: 0,
    };
    let ok = unsafe { K32GetPerformanceInfo(&mut p, p.cb) };
    if ok == 0 {
        return None;
    }
    let page = p.PageSize as u64;
    Some(PerfInfo {
        commit_total: (p.CommitTotal as u64).saturating_mul(page),
        commit_limit: (p.CommitLimit as u64).saturating_mul(page),
        commit_peak: (p.CommitPeak as u64).saturating_mul(page),
        system_cache: (p.SystemCache as u64).saturating_mul(page),
        kernel_total: (p.KernelTotal as u64).saturating_mul(page),
        kernel_paged: (p.KernelPaged as u64).saturating_mul(page),
        kernel_nonpaged: (p.KernelNonpaged as u64).saturating_mul(page),
        handle_count: p.HandleCount,
        process_count: p.ProcessCount,
        thread_count: p.ThreadCount,
    })
}

#[derive(Clone, Debug)]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
    pub working_set: u64,
    pub private_commit: u64,
    pub peak_working_set: u64,
}

/// Возвращает список процессов, отсортированный по убыванию рабочего набора.
pub fn process_list() -> Vec<ProcessInfo> {
    let mut result = Vec::new();
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
        return result;
    }

    let mut entry = ProcessEntry32W {
        dwSize: std::mem::size_of::<ProcessEntry32W>() as u32,
        cntUsage: 0,
        th32ProcessID: 0,
        th32DefaultHeapID: 0,
        th32ModuleID: 0,
        cntThreads: 0,
        th32ParentProcessID: 0,
        pcPriClassBase: 0,
        dwFlags: 0,
        szExeFile: [0; 260],
    };

    let mut ok = unsafe { Process32FirstW(snapshot, &mut entry) };
    while ok != 0 {
        let name_len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(260);
        let name = String::from_utf16_lossy(&entry.szExeFile[..name_len]);
        let (ws, commit, peak) = process_memory(entry.th32ProcessID).unwrap_or((0, 0, 0));
        result.push(ProcessInfo {
            pid: entry.th32ProcessID,
            name,
            working_set: ws as u64,
            private_commit: commit as u64,
            peak_working_set: peak as u64,
        });
        ok = unsafe { Process32NextW(snapshot, &mut entry) };
    }
    unsafe { CloseHandle(snapshot) };

    result.sort_by_key(|a| std::cmp::Reverse(a.working_set));
    result
}

/// (WorkingSetSize, PagefileUsage, PeakWorkingSetSize) в байтах.
fn process_memory(pid: u32) -> Option<(usize, usize, usize)> {
    let mut handle = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid) };
    if handle.is_null() {
        handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    }
    if handle.is_null() {
        return None;
    }
    let mut counters = ProcessMemoryCounters {
        cb: std::mem::size_of::<ProcessMemoryCounters>() as u32,
        PageFaultCount: 0,
        PeakWorkingSetSize: 0,
        WorkingSetSize: 0,
        QuotaPeakPagedPoolUsage: 0,
        QuotaPagedPoolUsage: 0,
        QuotaPeakNonPagedPoolUsage: 0,
        QuotaNonPagedPoolUsage: 0,
        PagefileUsage: 0,
        PeakPagefileUsage: 0,
    };
    let ok = unsafe { K32GetProcessMemoryInfo(handle, &mut counters, counters.cb) };
    unsafe { CloseHandle(handle) };
    if ok == 0 {
        None
    } else {
        Some((
            counters.WorkingSetSize,
            counters.PagefileUsage,
            counters.PeakWorkingSetSize,
        ))
    }
}

/// Запущена ли программа с повышенными правами (администратор, UAC подтверждён).
pub fn is_elevated() -> bool {
    unsafe {
        let mut token: Handle = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevated: u32 = 0;
        let mut ret_len: u32 = 0;
        let ok = GetTokenInformation(
            token,
            TOKEN_ELEVATION,
            (&mut elevated as *mut u32).cast(),
            std::mem::size_of::<u32>() as u32,
            &mut ret_len,
        );
        CloseHandle(token);
        ok != 0 && elevated != 0
    }
}

/// Включает привилегию в токене текущего процесса.
pub fn enable_privilege(name: &str) -> bool {
    let name_w = wide(name);
    unsafe {
        let mut token: Handle = std::ptr::null_mut();
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        ) == 0
        {
            return false;
        }

        let mut luid = Luid {
            LowPart: 0,
            HighPart: 0,
        };
        if LookupPrivilegeValueW(std::ptr::null(), name_w.as_ptr(), &mut luid) == 0 {
            CloseHandle(token);
            return false;
        }

        let tp = TokenPrivileges {
            PrivilegeCount: 1,
            Privileges: [LuidAndAttributes {
                Luid: luid,
                Attributes: SE_PRIVILEGE_ENABLED,
            }],
        };
        let ok = AdjustTokenPrivileges(
            token,
            0,
            &tp,
            std::mem::size_of::<TokenPrivileges>() as u32,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        let err = GetLastError();
        CloseHandle(token);
        ok != 0 && err != ERROR_NOT_ALL_ASSIGNED
    }
}

/// Очищает рабочий набор конкретного процесса.
pub fn empty_working_set(pid: u32) -> Result<(), u32> {
    unsafe {
        let handle = OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA,
            0,
            pid,
        );
        if handle.is_null() {
            return Err(GetLastError());
        }
        let ok = K32EmptyWorkingSet(handle);
        let err = GetLastError();
        CloseHandle(handle);
        if ok == 0 { Err(err) } else { Ok(()) }
    }
}

/// Минимизирует рабочий набор кэша системных файлов (нужна SeIncreaseQuotaPrivilege).
pub fn clear_system_file_cache() -> Result<(), u32> {
    let minus_one = usize::MAX;
    unsafe {
        let ok = SetSystemFileCacheSize(minus_one, minus_one, 0);
        if ok == 0 { Err(GetLastError()) } else { Ok(()) }
    }
}

/// Выполняет команду над списками памяти ядра (нужна SeProfileSingleProcessPrivilege).
pub fn memory_list_command(cmd: u32) -> Result<(), NtStatus> {
    let mut command = cmd;
    let status = unsafe {
        NtSetSystemInformation(
            SYSTEM_MEMORY_LIST_INFORMATION,
            (&mut command as *mut u32).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    };
    if status >= 0 { Ok(()) } else { Err(status) }
}

/// Перезапускает текущий исполняемый файл с повышенными правами (UAC),
/// сохраняя рабочую директорию.
pub fn relaunch_elevated(args: &str) -> Result<(), String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("не удалось определить путь к программе: {e}"))?;
    let exe_w = wide(&exe.to_string_lossy());
    let dir_w = exe
        .parent()
        .map(|d| wide(&d.to_string_lossy()));
    let verb_w = wide("runas");
    let args_w = if args.is_empty() {
        None
    } else {
        Some(wide(args))
    };

    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb_w.as_ptr(),
            exe_w.as_ptr(),
            args_w.as_ref().map_or(std::ptr::null(), |a| a.as_ptr()),
            dir_w.as_ref().map_or(std::ptr::null(), |d| d.as_ptr()),
            SW_SHOWNORMAL,
        )
    };
    let code = result as isize;
    if code > 32 {
        Ok(())
    } else {
        Err(format!(
            "ShellExecuteW вернул код {code} (возможно, запрос UAC отклонён)"
        ))
    }
}

/// Включает поддержку ANSI-последовательностей и UTF-8 в текущей консоли.
pub fn init_console() -> bool {
    unsafe {
        let title = wide("RAM Restore 0.2 — очистка оперативной памяти");
        SetConsoleTitleW(title.as_ptr());

        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut mode: u32 = 0;
        if GetConsoleMode(handle, &mut mode) == 0 {
            return false;
        }

        SetConsoleOutputCP(65001);
        SetConsoleCP(65001);
        SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) != 0
    }
}

/// Возвращает системное описание ошибки Win32 через FormatMessageW,
/// с понятным запасом для типовых кодов.
pub fn win32_error_text(code: u32) -> String {
    let fallback = match code {
        5 => "доступ запрещён (нужны права администратора)",
        87 => "неверный параметр",
        1314 => "привилегия не назначена (нужны права администратора)",
        0 => "неизвестная ошибка",
        _ => "",
    };

    let mut buffer: *mut u16 = std::ptr::null_mut();
    let len = unsafe {
        FormatMessageW(
            FORMAT_MESSAGE_ALLOCATE_BUFFER
                | FORMAT_MESSAGE_FROM_SYSTEM
                | FORMAT_MESSAGE_IGNORE_INSERTS,
            std::ptr::null(),
            code,
            0,
            (&mut buffer as *mut *mut u16).cast(),
            0,
            std::ptr::null(),
        )
    };

    if len > 0 && !buffer.is_null() {
        let slice = unsafe { std::slice::from_raw_parts(buffer, len as usize) };
        let text = String::from_utf16_lossy(slice)
            .trim()
            .replace(['\r', '\n'], " ");
        unsafe { LocalFree(buffer.cast()) };
        if !text.is_empty() {
            return format!("{text} (код {code})");
        }
    }

    if !fallback.is_empty() {
        fallback.to_string()
    } else {
        format!("код ошибки {code}")
    }
}

/// Человекочитаемое описание распространённых кодов NTSTATUS.
pub fn ntstatus_text(status: NtStatus) -> String {
    let code = status as u32;
    let desc = match code {
        0xC0000003 => "неверный класс системной информации (STATUS_INVALID_INFO_CLASS)",
        0xC000000D => "неверный параметр (STATUS_INVALID_PARAMETER)",
        0xC0000022 => "доступ запрещён (STATUS_ACCESS_DENIED)",
        0xC0000061 => "привилегия не удерживается (STATUS_PRIVILEGE_NOT_HELD)",
        _ => return format!("NTSTATUS 0x{code:08X}"),
    };
    format!("{desc} [0x{code:08X}]")
}
