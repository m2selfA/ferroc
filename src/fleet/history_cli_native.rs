//! cfg(test), Windows only: retain the original child process object at spawn.
//! Read-only counters survive Child::wait; never reopen by a recycled PID.
use serde_json::{Value, json};
use std::{
    ffi::c_void,
    io,
    os::windows::io::{AsRawHandle, BorrowedHandle, OwnedHandle},
};
#[repr(C)]
#[derive(Default)]
struct FileTime {
    low: u32,
    high: u32,
}
impl FileTime {
    fn value(&self) -> u64 {
        ((self.high as u64) << 32) | self.low as u64
    }
}
#[repr(C)]
#[derive(Default)]
struct IoCounters {
    read_ops: u64,
    write_ops: u64,
    other_ops: u64,
    read_bytes: u64,
    write_bytes: u64,
    other_bytes: u64,
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetProcessId(process: *mut c_void) -> u32;
    fn GetProcessTimes(
        process: *mut c_void,
        created: *mut FileTime,
        exited: *mut FileTime,
        kernel: *mut FileTime,
        user: *mut FileTime,
    ) -> i32;
    fn GetProcessIoCounters(process: *mut c_void, io: *mut IoCounters) -> i32;
    fn GetExitCodeProcess(process: *mut c_void, code: *mut u32) -> i32;
    fn QueryFullProcessImageNameW(
        process: *mut c_void,
        flags: u32,
        name: *mut u16,
        length: *mut u32,
    ) -> i32;
    fn WaitForSingleObject(object: *mut c_void, millis: u32) -> u32;
}
pub(super) struct NativeChild {
    handle: OwnedHandle,
    pid: u32,
    created: String,
    first: Value,
    image: Value,
}
fn check(value: i32) -> io::Result<()> {
    if value == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
fn counters(handle: &OwnedHandle) -> io::Result<Value> {
    let h = handle.as_raw_handle();
    let mut created = FileTime::default();
    let mut exited = FileTime::default();
    let mut kernel = FileTime::default();
    let mut user = FileTime::default();
    let mut io = IoCounters::default();
    let mut code = 0u32;
    // SAFETY: retained OwnedHandle and valid mutable ABI-compatible structures.
    unsafe {
        check(GetProcessTimes(
            h,
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        ))?;
        check(GetProcessIoCounters(h, &mut io))?;
        check(GetExitCodeProcess(h, &mut code))?;
    }
    let wait = unsafe { WaitForSingleObject(h, 0) };
    if wait != 0 && wait != 258 {
        return Err(io::Error::last_os_error());
    }
    Ok(
        json!({"creationFileTime":created.value().to_string(),"kernel100ns":kernel.value(),"user100ns":user.value(),"exited":wait==0,"rawExit":code,"io":{"readOps":io.read_ops,"writeOps":io.write_ops,"otherOps":io.other_ops,"readBytes":io.read_bytes,"writeBytes":io.write_bytes,"otherBytes":io.other_bytes}}),
    )
}
impl NativeChild {
    pub(super) fn capture(child: &tokio::process::Child, pid: u32) -> io::Result<Self> {
        let raw = child
            .raw_handle()
            .ok_or_else(|| io::Error::other("child native handle absent"))?;
        // SAFETY: Child remains borrowed and owns this handle until duplication ends.
        let handle = unsafe { BorrowedHandle::borrow_raw(raw) }.try_clone_to_owned()?;
        let actual = unsafe { GetProcessId(handle.as_raw_handle()) };
        if actual != pid {
            return Err(io::Error::other("original child process id differs"));
        }
        let first = counters(&handle)?;
        let created = first["creationFileTime"]
            .as_str()
            .and_then(|v| v.parse::<u64>().ok())
            .ok_or_else(|| io::Error::other("invalid native creation time"))?
            .to_string();
        let mut name = vec![0u16; 32768];
        let mut length = name.len() as u32;
        // The image can become unavailable after very fast exit; retain that error
        // separately, never substitute another process/path as a successful proof.
        let image = if unsafe {
            QueryFullProcessImageNameW(handle.as_raw_handle(), 0, name.as_mut_ptr(), &mut length)
        } != 0
        {
            json!({"status":"observed","actualPath":String::from_utf16_lossy(&name[..length as usize])})
        } else {
            json!({"status":"unavailable","osError":io::Error::last_os_error().raw_os_error()})
        };
        Ok(Self {
            handle,
            pid,
            created,
            first,
            image,
        })
    }
    pub(super) fn snapshot(&self) -> Value {
        match counters(&self.handle) {
            Ok(now) if now["creationFileTime"].as_str() == Some(self.created.as_str()) => {
                json!({"status":"observed","pid":self.pid,"method":"duplicate original Child HANDLE at spawn; retained through wait","image":self.image,"atSpawn":self.first,"now":now})
            }
            Ok(_) => json!({"status":"error","reason":"native creation identity changed"}),
            Err(error) => {
                json!({"status":"error","osError":error.raw_os_error(),"error":error.to_string(),"atSpawn":self.first,"image":self.image})
            }
        }
    }
}
