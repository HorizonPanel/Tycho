use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};
use windows_sys::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    System::Time::{FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime},
};
pub const DAY: i64 = 86400;
const EPOCH: i64 = 11644473600;
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
pub fn data_dir() -> PathBuf {
    if let Some(home) = std::env::var_os("HORIZON_HOME") {
        return home.into();
    }
    PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA")).join("Horizon")
}
pub fn local(t: i64) -> SYSTEMTIME {
    let ticks = ((t + EPOCH) * 10_000_000) as u64;
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    let mut result = SYSTEMTIME::default();
    // All pointers refer to live structures. Null selects the Windows time zone.
    unsafe {
        assert_ne!(FileTimeToSystemTime(&ft, &mut utc), 0);
        if SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut result) == 0 {
            return utc;
        }
    }
    result
}
pub fn to_local(t: i64) -> i64 {
    let mut ft = FILETIME::default();
    // Convert the local civil fields to the linear clock used for day boundaries.
    if unsafe { SystemTimeToFileTime(&local(t), &mut ft) } == 0 {
        return t;
    }
    (((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64) as i64 / 10_000_000 - EPOCH
}
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    std::fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = std::fs::File::create_new(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(tmp, path)
}
