//! This module holds the setup program's calls to Windows. They find where the app goes, write its
//! Start menu entry and Apps list entry, keep to one setup program at a time, run it as an
//! administrator, keep DLLs from loading from where it runs and tell a person what went wrong. The
//! module also holds the hash of the payload that the setup program was built with.
//!
//! These are the crate's only `unsafe` blocks. Each makes a call with the arguments the call
//! documents, and decides nothing inside the block.

use crate::Error;
use crate::install::DISPLAY_NAME;
use std::env;
use std::path::{Path, PathBuf};
use std::ptr;
use windows::Win32::Foundation::{
    BOOL, CloseHandle, ERROR_FILE_NOT_FOUND, HANDLE, HWND, WAIT_ABANDONED, WAIT_OBJECT_0,
};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, IPersistFile,
};
use windows::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE,
    REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW,
};
use windows::Win32::System::Threading::{
    CreateMutexW, GetExitCodeProcess, INFINITE, ReleaseMutex, WaitForSingleObject,
};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{
    FOLDERID_CommonPrograms, FOLDERID_LocalAppData, FOLDERID_ProgramFiles, FOLDERID_Programs,
    FOLDERID_Windows, IShellLinkW, IsUserAnAdmin, KF_FLAG_DEFAULT, SEE_MASK_NOCLOSEPROCESS,
    SHELLEXECUTEINFOW, SHGetKnownFolderPath, ShellExecuteExW, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW, SW_SHOWNORMAL};
use windows::core::{GUID, HSTRING, Interface, PCWSTR, PROPVARIANT};

/// This key holds the Apps list entry. Brave's browser names its own `BraveSoftware Brave-Browser`.
const UNINSTALL_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Uninstall\BraveSoftware Brave Bot Desktop";

/// contrib/sign-windows-app.py finds this in the section `.bbsetup` by its magic, and writes the
/// SHA-256 of the payload after it. payload.rs says why the hash is here.
#[repr(C)]
struct PayloadHash {
    magic: [u8; 8],
    sha256: [u8; 32],
}

#[allow(
    unsafe_code,
    reason = "puts the payload's hash into a section of its own, where the signing script finds it"
)]
#[used]
#[unsafe(link_section = ".bbsetup")]
static PAYLOAD_HASH: PayloadHash = PayloadHash {
    magic: *b"BBDIGEST",
    sha256: [0; 32],
};

/// Returns the SHA-256 of the payload this program was built with, or zeros for one built without.
#[allow(
    unsafe_code,
    reason = "reads the hash volatile, since the compiler would take it for the zeros it was built with"
)]
pub fn payload_hash() -> [u8; 32] {
    // SAFETY: the static is initialised and aligned, and nothing writes it while the program runs.
    unsafe { ptr::read_volatile(&raw const PAYLOAD_HASH.sha256) }
}

/// Makes Windows load the DLLs this program loads from now on only from System32. Otherwise it
/// would first look in the program's directory, such as Downloads, where others may have put a DLL
/// of the same name. COM and the shell load DLLs this way.
#[allow(unsafe_code, reason = "calls `SetDefaultDllDirectories`")]
pub fn load_libraries_from_system32() -> Result<(), Error> {
    // SAFETY: the call takes only flags.
    unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) }
        .map_err(|error| Error::new(format!("cannot restrict where DLLs load from: {error}")))
}

#[derive(Clone, Copy)]
pub enum Scope {
    User,
    Machine,
}

pub enum Value {
    Text(String),
    Number(u32),
}

pub fn install_root(scope: Scope) -> Result<PathBuf, Error> {
    let base = known_folder(match scope {
        Scope::User => &FOLDERID_LocalAppData,
        Scope::Machine => &FOLDERID_ProgramFiles,
    })?;
    let result = base
        .join("BraveSoftware")
        .join(DISPLAY_NAME)
        .join("Application");
    Ok(result)
}

pub fn shortcut(scope: Scope) -> Result<PathBuf, Error> {
    let programs = known_folder(match scope {
        Scope::User => &FOLDERID_Programs,
        Scope::Machine => &FOLDERID_CommonPrograms,
    })?;
    let result = programs.join(format!("{DISPLAY_NAME}.lnk"));
    Ok(result)
}

/// Write the Start menu entry at `path`, which starts `target` with `icon`'s icon. It carries
/// `app_id`, the AppUserModelID the app sets for itself, so that Windows takes a running app's
/// windows for the entry's, and an entry pinned to the taskbar for the app's.
#[allow(
    unsafe_code,
    reason = "creates the shell's IShellLinkW and calls its methods"
)]
pub fn write_shortcut(path: &Path, target: &Path, icon: &Path, app_id: &str) -> Result<(), Error> {
    let failed = |error: windows::core::Error| {
        Error::new(format!(
            "cannot write the Start menu entry {}: {error}",
            path.display()
        ))
    };
    // SAFETY: each call is made with the arguments it documents, on an interface this function
    // holds.
    unsafe {
        // This returns S_FALSE when COM is already initialised on this thread, which is as good.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(failed)?;
        link.SetPath(&HSTRING::from(target)).map_err(failed)?;
        if let Some(directory) = target.parent() {
            link.SetWorkingDirectory(&HSTRING::from(directory))
                .map_err(failed)?;
        }
        link.SetIconLocation(&HSTRING::from(icon), 0)
            .map_err(failed)?;
        link.SetDescription(&HSTRING::from(DISPLAY_NAME))
            .map_err(failed)?;
        let store: IPropertyStore = link.cast().map_err(failed)?;
        store
            .SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::from(app_id))
            .map_err(failed)?;
        store.Commit().map_err(failed)?;
        let file: IPersistFile = link.cast().map_err(failed)?;
        file.Save(&HSTRING::from(path), BOOL::from(true))
            .map_err(failed)?;
    }
    Ok(())
}

/// Write the Apps list entry, with `values` in it.
#[allow(
    unsafe_code,
    reason = "calls `RegCreateKeyExW`, `RegSetValueExW` and `RegCloseKey`"
)]
pub fn register(scope: Scope, values: &[(&str, Value)]) -> Result<(), Error> {
    let failed = |error: windows::core::Error| {
        Error::new(format!("cannot write the Apps list entry: {error}"))
    };
    let mut key = HKEY::default();
    // SAFETY: `key` receives the opened key, which is closed below.
    unsafe {
        RegCreateKeyExW(
            hive(scope),
            &HSTRING::from(UNINSTALL_KEY),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut key,
            None,
        )
        .ok()
        .map_err(failed)?;
    }
    let result = values.iter().try_for_each(|(name, value)| {
        let (kind, data) = match value {
            Value::Text(text) => (
                REG_SZ,
                text.encode_utf16()
                    .chain([0])
                    .flat_map(u16::to_le_bytes)
                    .collect::<Vec<u8>>(),
            ),
            Value::Number(number) => (REG_DWORD, number.to_le_bytes().to_vec()),
        };
        // SAFETY: `key` is open, and `data` is a value of the type `kind` says.
        unsafe { RegSetValueExW(key, &HSTRING::from(*name), 0, kind, Some(&data)) }
            .ok()
            .map_err(failed)
    });
    // SAFETY: `key` is open and is not used after this.
    let _ = unsafe { RegCloseKey(key) };
    result
}

/// Remove the Apps list entry, if there is one.
#[allow(unsafe_code, reason = "calls `RegDeleteTreeW`")]
pub fn unregister(scope: Scope) -> Result<(), Error> {
    // SAFETY: the call takes a predefined key and a path.
    let status = unsafe { RegDeleteTreeW(hive(scope), &HSTRING::from(UNINSTALL_KEY)) };
    if status != ERROR_FILE_NOT_FOUND {
        status
            .ok()
            .map_err(|error| Error::new(format!("cannot remove the Apps list entry: {error}")))?;
    }
    Ok(())
}

/// Returns the directory the setup program moves itself to when it uninstalls. For an
/// administrator that is Windows' own `SystemTemp`, which only administrators can write, as for
/// Chromium's setup program. Anyone else gets their own temporary directory.
pub fn temporary_directory() -> PathBuf {
    if is_administrator()
        && let Ok(windows) = known_folder(&FOLDERID_Windows)
    {
        let result = windows.join("SystemTemp");
        if result.is_dir() {
            return result;
        }
    }
    env::temp_dir()
}

/// Asks Windows to delete `path` at the next restart. Only an administrator may, so for anyone else
/// the file stays where it is.
#[allow(unsafe_code, reason = "calls `MoveFileExW`")]
pub fn delete_at_reboot(path: &Path) {
    // SAFETY: the call takes a path and no destination, which is how it schedules a deletion.
    let _ = unsafe {
        MoveFileExW(
            &HSTRING::from(path),
            PCWSTR::null(),
            MOVEFILE_DELAY_UNTIL_REBOOT,
        )
    };
}

/// Returns whether this process may change what belongs to the machine: Program Files, and the
/// machine's half of the registry.
#[allow(unsafe_code, reason = "calls `IsUserAnAdmin`")]
pub fn is_administrator() -> bool {
    // SAFETY: the call takes no arguments.
    unsafe { IsUserAnAdmin().as_bool() }
}

/// Run `program` with `arguments` as an administrator, which shows the UAC prompt, and return its
/// exit code once it exits. The arguments are flags without spaces, so they need no quoting.
#[allow(
    unsafe_code,
    reason = "calls `ShellExecuteExW`, `WaitForSingleObject`, `GetExitCodeProcess` and `CloseHandle`"
)]
#[allow(
    clippy::disallowed_methods,
    reason = "starts the setup program itself, which setup.rs passes as `program`"
)]
pub fn run_as_administrator(program: &Path, arguments: &[String]) -> Result<u32, Error> {
    let file = HSTRING::from(program.as_os_str());
    let parameters = HSTRING::from(arguments.join(" "));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: u32::try_from(size_of::<SHELLEXECUTEINFOW>()).unwrap_or(u32::MAX),
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: windows::core::w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: the strings `info` points to outlive the call, and the process handle it returns is
    // closed once it has been waited on.
    unsafe {
        ShellExecuteExW(&mut info).map_err(|error| {
            Error::new(format!(
                "cannot start {} as an administrator: {error}",
                program.display()
            ))
        })?;
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut result = 1;
        let read = GetExitCodeProcess(info.hProcess, &mut result);
        let _ = CloseHandle(info.hProcess);
        read.map_err(|error| Error::new(format!("cannot tell how setup went: {error}")))?;
        Ok(result)
    }
}

#[allow(unsafe_code, reason = "calls `MessageBoxW`")]
pub fn show_error(message: &str) {
    // SAFETY: the call takes two strings and no owner window.
    unsafe {
        MessageBoxW(
            HWND::default(),
            &HSTRING::from(message),
            &HSTRING::from(DISPLAY_NAME),
            MB_OK | MB_ICONERROR,
        );
    }
}

/// A setup program holds this while it changes an install of `scope`, so that two never do at once,
/// such as one the updater started and one a person started.
pub struct OneAtATime(HANDLE);

impl OneAtATime {
    #[allow(
        unsafe_code,
        reason = "calls `CreateMutexW`, `WaitForSingleObject` and `CloseHandle`"
    )]
    pub fn acquire(scope: Scope) -> Result<Self, Error> {
        let name = match scope {
            Scope::User => windows::core::w!(r"Local\BraveSoftware Brave Bot Desktop setup"),
            Scope::Machine => windows::core::w!(r"Global\BraveSoftware Brave Bot Desktop setup"),
        };
        // SAFETY: the mutex is closed on every path that does not hand it to `Self`, whose drop
        // closes it.
        unsafe {
            let handle = CreateMutexW(None, BOOL::from(false), name).map_err(|error| {
                Error::new(format!("cannot wait for another setup program: {error}"))
            })?;
            let waited = WaitForSingleObject(handle, INFINITE);
            // WAIT_ABANDONED means a setup program exited while it held the mutex, which leaves
            // the mutex to this one.
            if waited != WAIT_OBJECT_0 && waited != WAIT_ABANDONED {
                let _ = CloseHandle(handle);
                return Err(Error::new("cannot wait for another setup program"));
            }
            Ok(Self(handle))
        }
    }
}

impl Drop for OneAtATime {
    #[allow(unsafe_code, reason = "calls `ReleaseMutex` and `CloseHandle`")]
    fn drop(&mut self) {
        // SAFETY: this holds the mutex, which nothing uses after this.
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

fn hive(scope: Scope) -> HKEY {
    match scope {
        Scope::User => HKEY_CURRENT_USER,
        Scope::Machine => HKEY_LOCAL_MACHINE,
    }
}

#[allow(
    unsafe_code,
    reason = "calls `SHGetKnownFolderPath` and frees what it returns"
)]
fn known_folder(id: &GUID) -> Result<PathBuf, Error> {
    // SAFETY: the path the shell allocates is read once and then freed, as it documents.
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, HANDLE::default())
            .map_err(|error| Error::new(format!("cannot find a folder of the user's: {error}")))?;
        let result = path.to_string();
        CoTaskMemFree(Some(path.as_ptr().cast_const().cast()));
        result
            .map(PathBuf::from)
            .map_err(|_| Error::new("a folder of the user's has a path that is not Unicode"))
    }
}
