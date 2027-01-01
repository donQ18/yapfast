//! Yapfast always as administrator, for keybinds: Windows keeps what's typed
//! into a program run as administrator, as some games are, from one that
//! isn't, so push to talk goes quiet over them (docs/keybinds.md).
//!
//! Turning it on makes a scheduled task that runs Yapfast with the account's
//! highest privileges, which Windows asks about that once. A start without
//! them then runs the task in its place and ends, whether it came from the
//! icon, a link or signing in, and Windows doesn't ask again. The setting is
//! a value in the registry that names the program the task runs, so another
//! copy of Yapfast stays as it is, and a task that's gone or can't run only
//! means a start without the privileges.
//!
//! It costs what it says in Settings: the program lies in the person's own
//! folder, so whatever can change that folder can have it run as
//! administrator.

/// What the task starts Yapfast with, so that a start it made never runs the
/// task again: an account without the privileges gets none from it either.
pub const STARTED: &str = "--administrator-task";

/// Whether Yapfast always starts as administrator; none where there's no
/// such thing.
pub fn on() -> Option<bool> {
    #[cfg(windows)]
    {
        Some(native::on())
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Turns it on, which Windows asks about unless Yapfast has the privileges
/// already, or off. It waits for the answer.
pub fn set(on: bool) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        native::set(on)
    }
    #[cfg(not(windows))]
    {
        let _ = on;
        Err(std::io::Error::other("this is Windows' alone"))
    }
}

/// Turns it off where it's on for this copy, as uninstalling does: the task
/// would go on naming a program that's gone. Windows asks, as it did for
/// turning it on.
pub fn forget() -> std::io::Result<()> {
    if on() == Some(true) {
        set(false)
    } else {
        Ok(())
    }
}

/// Starts Yapfast again as administrator with `arguments`, where the person
/// asked for it and this start isn't. Whether it did, and this start is to
/// end.
pub fn hand_over(arguments: &[String], from_task: bool) -> bool {
    #[cfg(windows)]
    {
        !from_task && native::hand_over(arguments)
    }
    #[cfg(not(windows))]
    {
        let _ = (arguments, from_task);
        false
    }
}

/// Opens `page` in the browser as the person rather than as administrator,
/// which the browser would be too if Yapfast started it. Whether it did: not
/// where Yapfast has no privileges to shed.
pub fn open_page(page: &str) -> bool {
    #[cfg(windows)]
    {
        native::open_page(page)
    }
    #[cfg(not(windows))]
    {
        let _ = page;
        false
    }
}

/// The task, as Windows imports it: no trigger, as it runs only when asked;
/// no time limit, which would otherwise end Yapfast after three days; and an
/// ordinary priority, since a task's own is a background program's.
#[cfg(any(windows, test))]
fn task(program: &str, user: &str) -> String {
    let (program, user) = (escaped(program), escaped(user));
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Starts Yapfast as administrator without asking. Yapfast's settings turn it on and off.</Description>
  </RegistrationInfo>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>false</AllowHardTerminate>
    <StartWhenAvailable>false</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>5</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>"{program}"</Command>
      <Arguments>{STARTED} $(Arg0)</Arguments>
    </Exec>
  </Actions>
</Task>
"#
    )
}

#[cfg(any(windows, test))]
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The command line that opens `page` in the default browser; none for one
/// that would read as more than one argument.
#[cfg(any(windows, test))]
fn page_command(system: &str, page: &str) -> Option<String> {
    let web = page.starts_with("https://") || page.starts_with("http://");
    let whole = !page
        .chars()
        .any(|character| character == '"' || character.is_whitespace() || character.is_control());
    (web && whole && page.len() < 30_000)
        .then(|| format!(r#""{system}\rundll32.exe" url.dll,FileProtocolHandler {page}"#))
}

#[cfg(windows)]
mod native {
    use std::{io, path::PathBuf};

    use windows::{
        Win32::System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize,
            },
            TaskScheduler::{ITaskService, TaskScheduler},
            Variant::VARIANT,
        },
        core::BSTR,
    };
    use windows_sys::Win32::{
        Foundation::{
            CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, GetLastError, HANDLE, WAIT_OBJECT_0,
        },
        Security::{
            DuplicateTokenEx, GetTokenInformation, SecurityImpersonation, TOKEN_ADJUST_DEFAULT,
            TOKEN_ADJUST_SESSIONID, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_ELEVATION,
            TOKEN_QUERY, TokenElevation, TokenPrimary,
        },
        System::{
            Registry::{
                HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
                RegSetKeyValueW,
            },
            SystemInformation::GetSystemDirectoryW,
            Threading::{
                CreateProcessWithTokenW, GetCurrentProcess, GetExitCodeProcess, OpenProcess,
                OpenProcessToken, PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION,
                STARTUPINFOW, WaitForSingleObject,
            },
        },
        UI::{
            Shell::{
                SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
            },
            WindowsAndMessaging::{
                ASFW_ANY, AllowSetForegroundWindow, GetShellWindow, GetWindowThreadProcessId,
                SW_HIDE,
            },
        },
    };

    use crate::autostart::{path_text, windows_argument, windows_program};

    const KEY: &str = r"Software\Yapfast";
    const VALUE: &str = "Administrator";
    /// How long the task's program has to make or remove it.
    const PATIENCE: u32 = 30_000;

    /// A handle this closes.
    struct Held(HANDLE);

    impl Drop for Held {
        fn drop(&mut self) {
            // SAFETY: it's this value's own, closed once.
            unsafe { CloseHandle(self.0) };
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    fn program() -> io::Result<String> {
        path_text(std::env::current_exe()?)
    }

    /// The task's name, one for each account of the computer.
    fn name() -> String {
        let user = std::env::var("USERNAME").unwrap_or_default();
        let user: String = user
            .chars()
            .filter(|character| character.is_alphanumeric())
            .collect();
        format!("Yapfast administrator {user}")
    }

    /// The setting names this very program.
    pub(super) fn on() -> bool {
        let kept = kept();
        kept.is_some_and(|kept| program().is_ok_and(|program| kept.eq_ignore_ascii_case(&program)))
    }

    pub(super) fn set(on: bool) -> io::Result<()> {
        if on {
            let program = program()?;
            let user = match (std::env::var("USERDOMAIN"), std::env::var("USERNAME")) {
                (Ok(domain), Ok(user)) => format!(r"{domain}\{user}"),
                (_, Ok(user)) => user,
                _ => return Err(io::Error::other("no account name")),
            };
            let file = tempfile::Builder::new()
                .prefix("yapfast-task-")
                .suffix(".xml")
                .tempfile()?;
            // As the file says of itself: UTF-16, with its mark.
            let text: Vec<u8> = std::iter::once(0xfeff)
                .chain(super::task(&program, &user).encode_utf16())
                .flat_map(u16::to_le_bytes)
                .collect();
            // Closed, so the scheduler can read it; gone once this is done.
            let path = file.into_temp_path();
            std::fs::write(&path, text)?;
            let path = path_text(path.to_path_buf())?;
            schedule(&["/Create", "/TN", &name(), "/XML", &path, "/F"])?;
            keep(Some(&program))
        } else {
            // Off is off even if the task stays, as when Windows asked and
            // the person said no.
            keep(None)?;
            schedule(&["/Delete", "/TN", &name(), "/F"])
        }
    }

    /// Runs the system's own schtasks.exe with the privileges it needs.
    fn schedule(arguments: &[&str]) -> io::Result<()> {
        let program = wide(&path_text(system()?.join("schtasks.exe"))?);
        let line: Vec<String> = arguments
            .iter()
            .map(|argument| windows_argument(argument))
            .collect();
        let line = wide(&line.join(" "));
        // With the privileges there's nothing to ask.
        let verb = wide(if elevated() { "open" } else { "runas" });
        let mut asked = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            lpVerb: verb.as_ptr(),
            lpFile: program.as_ptr(),
            lpParameters: line.as_ptr(),
            nShow: SW_HIDE,
            // SAFETY: a plain structure for which zeros mean none.
            ..unsafe { std::mem::zeroed() }
        };
        // SAFETY: the structure and its NUL-terminated strings outlive the
        // call, which answers no to the question as an error; the process's
        // handle is this function's to close.
        unsafe {
            if ShellExecuteExW(&raw mut asked) == 0 {
                return Err(io::Error::last_os_error());
            }
            if asked.hProcess.is_null() {
                return Err(io::Error::other("the task scheduler didn't start"));
            }
            let process = Held(asked.hProcess);
            if WaitForSingleObject(process.0, PATIENCE) != WAIT_OBJECT_0 {
                return Err(io::Error::other("the task scheduler didn't answer"));
            }
            let mut code = 0;
            if GetExitCodeProcess(process.0, &raw mut code) == 0 {
                return Err(io::Error::last_os_error());
            }
            match code {
                0 => Ok(()),
                code => Err(io::Error::other(format!(
                    "the task scheduler refused ({code})"
                ))),
            }
        }
    }

    pub(super) fn hand_over(arguments: &[String]) -> bool {
        if elevated() || !on() {
            return false;
        }
        let line: Vec<String> = arguments
            .iter()
            .map(|argument| windows_argument(argument))
            .collect();
        // This start was the person's click, so the next one's window may
        // come to the front in its place.
        // SAFETY: no pointers.
        unsafe { AllowSetForegroundWindow(ASFW_ANY) };
        // On a thread of its own: the window's later needs COM another way.
        let ran = std::thread::spawn(move || run(&line.join(" "))).join();
        match ran {
            Ok(Ok(())) => true,
            Ok(Err(error)) => {
                tracing::warn!(%error, "could not start as administrator");
                false
            }
            Err(_) => false,
        }
    }

    /// Runs the task with these arguments in place of its `$(Arg0)`.
    fn run(arguments: &str) -> windows::core::Result<()> {
        // SAFETY: COM starts on this thread before anything of it is used
        // and ends after the last of it, which `run_task` lets go of.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let ran = run_task(arguments);
            CoUninitialize();
            ran
        }
    }

    /// # Safety
    ///
    /// COM runs on this thread.
    unsafe fn run_task(arguments: &str) -> windows::core::Result<()> {
        let none = VARIANT::default();
        // SAFETY: as this function's own.
        unsafe {
            let service: ITaskService =
                CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
            service.Connect(&none, &none, &none, &none)?;
            let task = service
                .GetFolder(&BSTR::from("\\"))?
                .GetTask(&BSTR::from(name()))?;
            task.Run(&VARIANT::from(BSTR::from(arguments)))?;
        }
        Ok(())
    }

    /// Whether this process has the administrator's privileges.
    fn elevated() -> bool {
        let mut token: HANDLE = std::ptr::null_mut();
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut size = 0;
        // SAFETY: the token is closed, and the answer goes to a structure of
        // the size stated.
        unsafe {
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) == 0 {
                return false;
            }
            let token = Held(token);
            GetTokenInformation(
                token.0,
                TokenElevation,
                (&raw mut elevation).cast(),
                size_of::<TOKEN_ELEVATION>() as u32,
                &raw mut size,
            ) != 0
                && elevation.TokenIsElevated != 0
        }
    }

    pub(super) fn open_page(page: &str) -> bool {
        if !elevated() {
            return false;
        }
        let Some(line) = system()
            .and_then(path_text)
            .ok()
            .and_then(|system| super::page_command(&system, page))
        else {
            return false;
        };
        match as_the_person(&line) {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!(%error, "could not start the browser without the privileges");
                false
            }
        }
    }

    /// Runs a command line as the desktop's own shell runs: the person,
    /// without the administrator's privileges.
    fn as_the_person(line: &str) -> io::Result<()> {
        let failed = || {
            // SAFETY: no arguments.
            Err(io::Error::from_raw_os_error(
                unsafe { GetLastError() } as i32
            ))
        };
        let mut line = wide(line);
        // SAFETY: each handle is checked before it's used and closed after,
        // and each structure and string outlives its call.
        unsafe {
            let shell = GetShellWindow();
            let mut process = 0;
            if shell.is_null() || GetWindowThreadProcessId(shell, &raw mut process) == 0 {
                return Err(io::Error::other("no desktop"));
            }
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
            if process.is_null() {
                return failed();
            }
            let process = Held(process);
            let mut token: HANDLE = std::ptr::null_mut();
            if OpenProcessToken(process.0, TOKEN_DUPLICATE, &raw mut token) == 0 {
                return failed();
            }
            let token = Held(token);
            let mut own: HANDLE = std::ptr::null_mut();
            let rights = TOKEN_QUERY
                | TOKEN_DUPLICATE
                | TOKEN_ASSIGN_PRIMARY
                | TOKEN_ADJUST_DEFAULT
                | TOKEN_ADJUST_SESSIONID;
            if DuplicateTokenEx(
                token.0,
                rights,
                std::ptr::null(),
                SecurityImpersonation,
                TokenPrimary,
                &raw mut own,
            ) == 0
            {
                return failed();
            }
            let own = Held(own);
            let start = STARTUPINFOW {
                cb: size_of::<STARTUPINFOW>() as u32,
                ..std::mem::zeroed()
            };
            let mut started: PROCESS_INFORMATION = std::mem::zeroed();
            if CreateProcessWithTokenW(
                own.0,
                0,
                std::ptr::null(),
                line.as_mut_ptr(),
                0,
                std::ptr::null(),
                std::ptr::null(),
                &raw const start,
                &raw mut started,
            ) == 0
            {
                return failed();
            }
            drop((Held(started.hProcess), Held(started.hThread)));
        }
        Ok(())
    }

    /// Windows' own folder of programs, so nothing else named as one of them
    /// runs with the privileges.
    fn system() -> io::Result<PathBuf> {
        let mut path = [0u16; 260];
        // SAFETY: the buffer is as long as stated.
        let length = unsafe { GetSystemDirectoryW(path.as_mut_ptr(), path.len() as u32) } as usize;
        match path.get(..length) {
            Some(path) if length > 0 => Ok(String::from_utf16_lossy(path).into()),
            _ => Err(io::Error::last_os_error()),
        }
    }

    /// The program the setting names.
    fn kept() -> Option<String> {
        let (key, value) = (wide(KEY), wide(VALUE));
        let mut text = vec![0u16; 1024];
        let mut size = (text.len() * 2) as u32;
        // SAFETY: the strings are NUL-terminated and `text` is as long as
        // stated.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                text.as_mut_ptr().cast(),
                &raw mut size,
            )
        };
        (status == ERROR_SUCCESS).then(|| {
            let end = text
                .iter()
                .position(|unit| *unit == 0)
                .unwrap_or(text.len());
            String::from_utf16_lossy(&text[..end])
        })
    }

    /// Writes the setting, or removes it.
    fn keep(program: Option<&str>) -> io::Result<()> {
        let (key, value) = (wide(KEY), wide(VALUE));
        // SAFETY: the strings are NUL-terminated and the text is as long as
        // stated.
        let status = unsafe {
            match program.map(wide) {
                Some(text) => RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    key.as_ptr(),
                    value.as_ptr(),
                    REG_SZ,
                    text.as_ptr().cast(),
                    (text.len() * 2) as u32,
                ),
                None => RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr()),
            }
        };
        match status {
            ERROR_SUCCESS => Ok(()),
            ERROR_FILE_NOT_FOUND if program.is_none() => Ok(()),
            status => Err(io::Error::from_raw_os_error(status as i32)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_task_runs_yapfast_with_the_highest_privileges_and_no_time_limit() {
        let task = task(r"C:\Tom & Ann\Yapfast\yapfast.exe", r"PC\Tom & Ann");
        for part in [
            r#"<Command>"C:\Tom &amp; Ann\Yapfast\yapfast.exe"</Command>"#,
            r"<UserId>PC\Tom &amp; Ann</UserId>",
            "<Arguments>--administrator-task $(Arg0)</Arguments>",
            "<RunLevel>HighestAvailable</RunLevel>",
            "<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>",
            "<Priority>5</Priority>",
        ] {
            assert!(task.contains(part), "{part}");
        }
        assert!(!task.contains("Trigger"), "it runs only when asked");
    }

    #[test]
    fn a_page_is_one_argument_or_none() {
        let system = r"C:\Windows\System32";
        assert_eq!(
            page_command(system, "https://discord.com/a?b=1&c=2#d").as_deref(),
            Some(
                r#""C:\Windows\System32\rundll32.exe" url.dll,FileProtocolHandler https://discord.com/a?b=1&c=2#d"#
            )
        );
        for page in [
            "https://a.example/\" calc",
            "https://a.example/ b",
            "file:///C:/x.exe",
            r"C:\x.exe",
        ] {
            assert_eq!(page_command(system, page), None, "{page}");
        }
    }
}
