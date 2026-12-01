//! Job creation, attachment, accounting and suspended-thread resumption adapted
//! from many-ai-cli rust/src/process/mod.rs at 160e1c0a (MIT).
use std::io;
use std::mem::{self, size_of};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::{
        JobObjects::*,
        Threading::{CREATE_NO_WINDOW, CREATE_SUSPENDED},
    },
};
pub struct OwnedJob(OwnedHandle);
impl OwnedJob {
    pub(crate) fn create() -> io::Result<Self> {
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return Err(io::Error::last_os_error());
            }
            let owned = Self(OwnedHandle::from_raw_handle(job));
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                &limits as *const _ as _,
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(owned)
        }
    }
    pub(crate) fn assign(&self, process: HANDLE) -> io::Result<()> {
        // Caller retains its suspended process until assignment succeeds.
        if unsafe { AssignProcessToJobObject(self.as_raw_handle(), process) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    pub(crate) fn as_raw_handle(&self) -> HANDLE {
        self.0.as_raw_handle()
    }
    pub(crate) fn terminate_checked(&self) -> io::Result<()> {
        if unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    pub(crate) fn active_processes(&self) -> io::Result<u32> {
        let mut accounting: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { mem::zeroed() };
        if unsafe {
            QueryInformationJobObject(
                self.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                &mut accounting as *mut _ as _,
                size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                std::ptr::null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(accounting.ActiveProcesses)
    }
    pub(crate) fn fixture_member_ids(&self) -> io::Result<[usize; 2]> {
        // PROCESS_ID_LIST has a trailing, variable-length array of pointer-sized IDs.
        #[repr(C)]
        #[derive(Default)]
        struct TwoIds {
            first: JOBOBJECT_BASIC_PROCESS_ID_LIST,
            second: usize,
        }
        let mut ids = TwoIds::default();
        if unsafe {
            QueryInformationJobObject(
                self.as_raw_handle(),
                JobObjectBasicProcessIdList,
                &mut ids as *mut _ as _,
                size_of::<TwoIds>() as u32,
                std::ptr::null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        if ids.first.NumberOfProcessIdsInList != 2 || ids.first.NumberOfAssignedProcesses != 2 {
            return Err(io::Error::other(
                "expected the fixture child and grandchild",
            ));
        }
        Ok([ids.first.ProcessIdList[0], ids.second])
    }
}
/// A CREATE_SUSPENDED child has only its primary thread until resumed.
/// The thread is found by snapshotting only our still-owned child process
/// (not every thread on the machine), and it is resumed only after the
/// process is attached to the kill-on-close Job.
pub fn resume_primary(child: &Child) -> io::Result<()> {
    use windows_sys::Win32::{
        Foundation::ERROR_NO_MORE_ITEMS,
        System::{
            Diagnostics::ProcessSnapshotting::*,
            Threading::{GetCurrentProcess, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME},
        },
    };
    let process = child.as_raw_handle();
    // SAFETY: `process` is the child's handle, owned by `child` for this whole
    // call. The snapshot and walk marker are freed on every path before the
    // thread is touched; the thread handle is closed on every path; only our
    // own suspended child's primary thread is selected.
    unsafe {
        let mut snapshot: HPSS = std::ptr::null_mut();
        let status = PssCaptureSnapshot(process, PSS_CAPTURE_THREADS, 0, &mut snapshot);
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        let mut marker: HPSSWALK = std::ptr::null_mut();
        let mut status = PssWalkMarkerCreate(std::ptr::null(), &mut marker);
        let mut entry: PSS_THREAD_ENTRY = mem::zeroed();
        if status == 0 {
            status = PssWalkSnapshot(
                snapshot,
                PSS_WALK_THREADS,
                marker,
                &mut entry as *mut _ as _,
                size_of::<PSS_THREAD_ENTRY>() as u32,
            );
            PssWalkMarkerFree(marker);
        }
        // The snapshot is allocated in this process, so it is freed through this
        // process's handle. Passing the child's handle fails with
        // ERROR_PARTIAL_COPY (299) and leaves a 4 KiB section handle behind on
        // every spawn. A failed free is not worth refusing to start the child, so
        // only test builds treat it as fatal.
        let freed = PssFreeSnapshot(GetCurrentProcess(), snapshot);
        #[cfg(test)]
        assert_eq!(freed, 0, "PssFreeSnapshot failed; the snapshot leaks");
        #[cfg(not(test))]
        let _ = freed;
        if status == ERROR_NO_MORE_ITEMS {
            return Err(io::Error::other("suspended child primary thread not found"));
        }
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        let thread = OpenThread(THREAD_SUSPEND_RESUME, 0, entry.ThreadId);
        if thread.is_null() {
            return Err(io::Error::last_os_error());
        }
        let previous = ResumeThread(thread);
        let error = io::Error::last_os_error();
        CloseHandle(thread);
        if previous == 1 {
            Ok(())
        } else if previous == u32::MAX {
            Err(error)
        } else {
            Err(io::Error::other("unexpected child suspension state"))
        }
    }
}
pub fn spawn(command: &mut Command) -> io::Result<(Child, OwnedJob)> {
    let job = OwnedJob::create()?;
    let mut child = command
        .creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW)
        .spawn()?;
    if let Err(error) = job
        .assign(child.as_raw_handle())
        .and_then(|()| resume_primary(&child))
    {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    Ok((child, job))
}
