//! The drives of this computer, and running as administrator.

use windows::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, LUID};
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Shell::{IsUserAnAdmin, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW, SW_SHOWNORMAL};
use windows::core::{HSTRING, PCWSTR, w};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Removable,
    Local,
    Network,
    Ram,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Disk {
    /// `C:\`
    pub root: String,
    pub name: String,
    pub file_system: String,
    pub kind: Kind,
    pub total: u64,
    pub free: u64,
}

impl Disk {
    pub fn used(&self) -> u64 {
        self.total - self.free
    }
}

/// (total, free) of the disk where `path` is.
pub fn space(path: &str) -> Option<(u64, u64)> {
    let (mut total, mut free) = (0, 0);
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(path), None, Some(&mut total), Some(&mut free)) }.ok()?;
    Some((total, free.min(total)))
}

fn text(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

/// Every drive letter that can be read now: disks, memory sticks and network.
pub fn list() -> Vec<Disk> {
    let mask = unsafe { GetLogicalDrives() };
    let letters = (0..26u8).filter(|i| mask & (1 << i) != 0);
    letters
        .filter_map(|i| {
            let root = format!("{}:\\", (b'A' + i) as char);
            let wide = HSTRING::from(root.as_str());
            let kind = match unsafe { GetDriveTypeW(&wide) } {
                2 => Kind::Removable,
                3 => Kind::Local,
                4 => Kind::Network,
                6 => Kind::Ram,
                _ => return None,
            };
            let (mut name, mut fs) = ([0u16; 261], [0u16; 261]);
            unsafe { GetVolumeInformationW(&wide, Some(&mut name), None, None, None, Some(&mut fs)) }.ok()?;
            let (total, free) = space(&root)?;
            Some(Disk { root, name: text(&name), file_system: text(&fs), kind, total, free })
        })
        .collect()
}

pub fn is_admin() -> bool {
    unsafe { IsUserAnAdmin() }.as_bool()
}

/// As administrator, this privilege lets any folder be listed, System Volume Information included.
pub fn enable_backup_privilege() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut luid = LUID::default();
        let mut ok = LookupPrivilegeValueW(None, w!("SeBackupPrivilege"), &mut luid).is_ok();
        if ok {
            let wanted = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }],
            };
            // It succeeds even when the privilege was not given; only the last error tells.
            ok = AdjustTokenPrivileges(token, false, Some(&wanted), 0, None, None).is_ok() && GetLastError().0 == 0;
        }
        let _ = CloseHandle(token);
        ok
    }
}

/// Opens this program again as administrator, already reading `root`. False when Windows was told no.
pub fn reopen_as_admin(root: Option<&str>) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let args = root.map(|r| format!("--scan {}", r.trim_end_matches('\\'))).unwrap_or_default();
    let answer = unsafe {
        ShellExecuteW(None, w!("runas"), &HSTRING::from(exe.as_os_str()), &HSTRING::from(args), PCWSTR::null(), SW_SHOWNORMAL)
    };
    answer.0 as usize > 32
}

/// For when there is no window to say it in.
pub fn tell(title: &str, text: &str) {
    unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(title), MB_OK | MB_ICONERROR) };
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_system_disk_is_listed() {
        let system = std::env::var("SystemDrive").unwrap() + "\\";
        let disks = super::list();
        let d = disks.iter().find(|d| d.root == system).expect("system disk");
        assert!(d.total > 0 && d.used() > 0 && !d.file_system.is_empty());
    }
}
