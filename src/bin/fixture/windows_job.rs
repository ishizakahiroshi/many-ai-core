//! Job creation, attachment, accounting and suspended-thread resumption adapted
//! from many-ai-cli rust/src/process/mod.rs at 160e1c0a (MIT).
use std::io;
use std::mem::{self, size_of};
use std::os::windows::io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command};
use windows_sys::Win32::{
    Foundation::HANDLE,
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
#[path = "../../windows_resume.rs"]
mod windows_resume;
pub fn spawn(command: &mut Command) -> io::Result<(Child, OwnedJob)> {
    let job = OwnedJob::create()?;
    let mut child = command
        .creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW)
        .spawn()?;
    if let Err(error) = job
        .assign(child.as_raw_handle())
        .and_then(|()| windows_resume::resume_primary(child.as_handle()))
    {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    Ok((child, job))
}
