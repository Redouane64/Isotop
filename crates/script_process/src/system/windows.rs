// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Windows asks the token of a process about everything that has a name: files, devices,
//! and other processes. That of the restricted process belongs to nobody, so nothing is open
//! to it. Browsers do the same for the pages that they show. The network doesn't ask for
//! that, but it refuses apps that have not declared that they need it, and the token also
//! says that this is such an app.

use std::ffi::{OsStr, c_void};
use std::fs::File;
use std::io;
use std::marker::PhantomData;
use std::mem::{offset_of, size_of, size_of_val, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::Duration;
use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessBasicInformation};
use windows_sys::Win32::Foundation::{
    FILETIME, GENERIC_ALL, HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, LocalFree,
    SetHandleInformation,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::Isolation::DeriveAppContainerSidFromAppContainerName;
use windows_sys::Win32::Security::{
    CreateRestrictedToken, CreateWellKnownSid, DISABLE_MAX_PRIVILEGE, DuplicateTokenEx, FreeSid,
    GetTokenInformation, IsTokenRestricted, PSID, RevertToSelf, SECURITY_ATTRIBUTES,
    SECURITY_CAPABILITIES, SID_AND_ATTRIBUTES, SecurityImpersonation, SetTokenInformation,
    TOKEN_ADJUST_DEFAULT, TOKEN_ALL_ACCESS, TOKEN_GROUPS, TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
    TOKEN_USER, TokenGroups, TokenImpersonation, TokenIntegrityLevel, TokenIsAppContainer,
    TokenUser, WELL_KNOWN_SID_TYPE, WinLowLabelSid, WinNullSid, WinUntrustedLabelSid,
};
use windows_sys::Win32::System::Console::{GetStdHandle, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
use windows_sys::Win32::System::Diagnostics::Debug::{
    ReadProcessMemory, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SEM_NOOPENFILEERRORBOX,
    SetErrorMode, WriteProcessMemory,
};
use windows_sys::Win32::System::JobObjects::{
    CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS, JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
    JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicUIRestrictions, JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows_sys::Win32::System::Pipes::{CreatePipe, PeekNamedPipe};
use windows_sys::Win32::System::StationsAndDesktops::{CloseDesktop, CreateDesktopW, HDESK};
use windows_sys::Win32::System::SystemServices::{
    JOB_OBJECT_UILIMIT_ALL, JOB_OBJECT_UILIMIT_IME, SE_GROUP_INTEGRITY,
};
use windows_sys::Win32::System::Threading::{
    CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessAsUserW, DETACHED_PROCESS,
    DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess,
    GetProcessTimes, INFINITE, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
    OpenProcessToken, PEB, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_JOB_LIST,
    PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY, PROCESS_BASIC_INFORMATION, PROCESS_INFORMATION,
    ProcessDynamicCodePolicy, ProcessExtensionPointDisablePolicy, ResumeThread,
    STARTF_USESTDHANDLES, STARTUPINFOEXW, SetProcessMitigationPolicy, SetThreadToken,
    TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
};
use windows_sys::core::BOOL;

/// Programs that want to be in every other, such as keyboard drivers.
const NO_EXTENSION_POINTS: u64 = 1 << 32;

pub fn this_program() -> io::Result<PathBuf> {
    std::env::current_exe()
}

pub struct Child {
    process: OwnedHandle,
    /// Ends the process when it closes, even if the game crashes.
    _job: OwnedHandle,
    _desktop: Desktop,
}

impl Child {
    /// Also returns how to write to it, and how to read from it.
    pub fn start(program: &Path, argument: &str) -> io::Result<(Self, File, File)> {
        let (its_from, to) = pipe()?;
        let (from, its_to) = pipe()?;
        let job = job()?;
        let (token, token_to_start) = (nobody()?, weaker()?);
        let desktop = Desktop::new()?;

        let its_ends = [raw(&its_from), raw(&its_to)];
        for end in its_ends {
            // SAFETY: the handle is open.
            check(unsafe { SetHandleInformation(end, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) })?;
        }
        let jobs = [raw(&job)];
        let policies = NO_EXTENSION_POINTS;
        let mut attributes = Attributes::new(3)?;
        attributes.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &its_ends)?;
        attributes.set(PROC_THREAD_ATTRIBUTE_JOB_LIST, &jobs)?;
        attributes.set(PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY, &policies)?;

        // SAFETY: zeros are valid for these.
        let (mut startup, mut started): (STARTUPINFOEXW, PROCESS_INFORMATION) =
            unsafe { (zeroed(), zeroed()) };
        startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        startup.StartupInfo.hStdInput = its_ends[0];
        startup.StartupInfo.hStdOutput = its_ends[1];
        let mut desktop_name = desktop.name.clone();
        startup.StartupInfo.lpDesktop = desktop_name.as_mut_ptr();
        startup.lpAttributeList = attributes.list();

        // What else is in the environment is none of its business.
        let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        let mut environment = wide(&["SystemRoot=".as_ref(), &system]);
        environment.push(0);
        let mut command = wide(&[
            "\"".as_ref(),
            program.as_ref(),
            format!("\" {argument}").as_ref(),
        ]);
        // SAFETY: every text ends with a zero, and everything outlives the call. It passes
        // on only the handles in the list.
        check(unsafe {
            CreateProcessAsUserW(
                raw(&token),
                wide(&[program.as_ref()]).as_ptr(),
                command.as_mut_ptr(),
                null(),
                null(),
                1,
                CREATE_SUSPENDED
                    | CREATE_UNICODE_ENVIRONMENT
                    | DETACHED_PROCESS
                    | EXTENDED_STARTUPINFO_PRESENT,
                environment.as_ptr().cast(),
                wide(&[&system]).as_ptr(),
                &startup.StartupInfo,
                &mut started,
            )
        })?;
        // SAFETY: the system has just opened both for this process.
        let (process, thread) = unsafe {
            (
                OwnedHandle::from_raw_handle(started.hProcess),
                OwnedHandle::from_raw_handle(started.hThread),
            )
        };
        let child = Self {
            process,
            _job: job,
            _desktop: desktop,
        };
        load_with_one_thread(&child.process)?;
        forbid_windows(&child._job);
        // SAFETY: both handles are open.
        unsafe {
            check(SetThreadToken(&raw(&thread), raw(&token_to_start)))?;
            if ResumeThread(raw(&thread)) == u32::MAX {
                return Err(io::Error::last_os_error());
            }
        }
        Ok((child, to.into(), from.into()))
    }

    /// Ends it at once, if it still runs.
    pub fn end(&mut self) {
        // SAFETY: the handle is open.
        unsafe {
            TerminateProcess(raw(&self.process), 1);
            WaitForSingleObject(raw(&self.process), INFINITE);
        }
    }

    /// How long it has calculated, with all its threads.
    pub fn worked(&self) -> Option<Duration> {
        // SAFETY: zeros are valid times, and the system writes four of them.
        let [system, user] = unsafe {
            let mut times: [FILETIME; 4] = zeroed();
            let [began, ended, system, user] = &mut times;
            check(GetProcessTimes(
                raw(&self.process),
                began,
                ended,
                system,
                user,
            ))
            .ok()?;
            [*system, *user]
        };
        let count =
            |time: FILETIME| u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
        // Windows counts in 100 nanoseconds.
        Some(Duration::from_nanos((count(system) + count(user)) * 100))
    }

    /// Its job has a limit for this.
    pub fn is_too_large(&self) -> bool {
        false
    }
}

/// How to read from the game, and how to write to it.
pub fn streams() -> io::Result<(File, File)> {
    // SAFETY: nothing else in this process uses the two, and they stay open until it ends.
    unsafe {
        // Without a window that reports a crash.
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
        let handles = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE].map(|which| GetStdHandle(which));
        let missing = [null_mut(), INVALID_HANDLE_VALUE];
        if handles.iter().any(|handle| missing.contains(handle)) {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let [from, to] = handles.map(|handle| File::from_raw_handle(handle));
        Ok((from, to))
    }
}

/// Whether there is something to read, or the other side has ended. Doesn't wait.
pub fn has_arrived(from: &File) -> bool {
    let mut bytes = 0;
    // SAFETY: the file is open, and the system writes one number.
    let result = unsafe {
        let from = from.as_raw_handle();
        PeekNamedPipe(from, null_mut(), 0, null_mut(), &mut bytes, null_mut())
    };
    result == 0 || bytes > 0
}

pub fn restrict() -> Result<(), String> {
    let failed = |what: &str| format!("{what}: {}", io::Error::last_os_error());
    let because = |what: &'static str| move |error: io::Error| format!("{what}: {error}");
    let token = own_token(TOKEN_QUERY | TOKEN_ADJUST_DEFAULT).map_err(because("the token"))?;
    // SAFETY: the handle is open.
    let is_restricted = unsafe { IsTokenRestricted(raw(&token)) } != 0;
    // Somebody else than the game may have started this.
    if !is_restricted || !is_app(&token).map_err(because("the token"))? {
        return Err("it has the wrong token".into());
    }
    set_integrity(&token, WinUntrustedLabelSid).map_err(because("the integrity"))?;
    drop(token);
    // From here on, Windows asks the token that belongs to nobody. No handle to the other
    // one is left, so there is no way back.
    // SAFETY: this only takes rights from the thread.
    if unsafe { RevertToSelf() } == 0 {
        return Err(failed("the token of the thread"));
    }
    // The first bit forbids it, in both of these.
    let flags = 1_u32;
    for (what, policy) in [
        ("extension points", ProcessExtensionPointDisablePolicy),
        ("new code", ProcessDynamicCodePolicy),
    ] {
        let (place, size) = ((&raw const flags).cast(), size_of_val(&flags));
        // SAFETY: the system reads one number of this size.
        if unsafe { SetProcessMitigationPolicy(policy, place, size) } == 0 {
            return Err(failed(what));
        }
    }
    match this_program().and_then(File::open) {
        Ok(_) => Err("it can still open files".into()),
        Err(_) => Ok(()),
    }
}

/// A token that belongs to nobody. Windows asks it twice: who it belongs to, which may only
/// forbid something, and whether the null group may do it, which nobody ever allows.
fn nobody() -> io::Result<OwnedHandle> {
    let own = own_token(TOKEN_ALL_ACCESS)?;
    let members = Members::of(&own)?;
    let mut null_group = sid(WinNullSid)?;
    let only = [SID_AND_ATTRIBUTES {
        Sid: null_group.as_mut_ptr().cast(),
        Attributes: 0,
    }];
    let token = restricted(&own, &members.all(), &only)?;
    set_integrity(&token, WinLowLabelSid)?;
    app(&token)
}

/// What the first thread has until [`restrict`], to load libraries. Windows lets it use only
/// a token of the same app that is restricted as well, so this is one, to its own groups.
fn weaker() -> io::Result<OwnedHandle> {
    let own = own_token(TOKEN_ALL_ACCESS)?;
    let members = Members::of(&own)?;
    let token = restricted(&own, &[], &members.all())?;
    set_integrity(&token, WinLowLabelSid)?;
    let token = app(&token)?;
    let mut copy = null_mut();
    // SAFETY: the handle is open, and the system writes another one.
    unsafe {
        check(DuplicateTokenEx(
            raw(&token),
            TOKEN_ALL_ACCESS,
            null(),
            SecurityImpersonation,
            TokenImpersonation,
            &mut copy,
        ))?;
        Ok(OwnedHandle::from_raw_handle(copy))
    }
}

#[link(name = "api-ms-win-security-appcontainer-l1-1-0", kind = "raw-dylib")]
unsafe extern "system" {
    /// Documented, but missing in `windows-sys`.
    fn CreateAppContainerToken(
        token: HANDLE,
        capabilities: *const SECURITY_CAPABILITIES,
        new: *mut HANDLE,
    ) -> BOOL;
}

/// The same token for an app that declares nothing that it needs, such as the network.
/// Nothing is installed for it.
fn app(token: &OwnedHandle) -> io::Result<OwnedHandle> {
    let name = wide(&["Isotope.Scripts".as_ref()]);
    let (mut app, mut new) = (null_mut(), null_mut());
    // SAFETY: the name ends with a zero. The system writes its number, which is freed once,
    // and then a new handle.
    unsafe {
        let result = DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &mut app);
        if result != 0 {
            return Err(io::Error::from_raw_os_error(result));
        }
        let capabilities = SECURITY_CAPABILITIES {
            AppContainerSid: app,
            ..zeroed()
        };
        let made = check(CreateAppContainerToken(raw(token), &capabilities, &mut new));
        FreeSid(app);
        made?;
        Ok(OwnedHandle::from_raw_handle(new))
    }
}

fn is_app(token: &OwnedHandle) -> io::Result<bool> {
    let (mut is_app, mut size) = (0_u32, 0);
    let to = (&raw mut is_app).cast();
    // SAFETY: the system writes one number of this size.
    check(unsafe { GetTokenInformation(raw(token), TokenIsAppContainer, to, 4, &mut size) })?;
    Ok(is_app != 0)
}

fn own_token(access: u32) -> io::Result<OwnedHandle> {
    let mut token = null_mut();
    // SAFETY: the system writes one handle.
    unsafe {
        check(OpenProcessToken(GetCurrentProcess(), access, &mut token))?;
        Ok(OwnedHandle::from_raw_handle(token))
    }
}

fn restricted(
    token: &OwnedHandle,
    disabled: &[SID_AND_ATTRIBUTES],
    only: &[SID_AND_ATTRIBUTES],
) -> io::Result<OwnedHandle> {
    let mut new = null_mut();
    // SAFETY: both lists have that length, and the system only reads them.
    unsafe {
        check(CreateRestrictedToken(
            raw(token),
            DISABLE_MAX_PRIVILEGE,
            disabled.len() as u32,
            disabled.as_ptr(),
            0,
            null(),
            only.len() as u32,
            only.as_ptr(),
            &mut new,
        ))?;
        Ok(OwnedHandle::from_raw_handle(new))
    }
}

/// Windows lets nothing change what has a higher one.
fn set_integrity(token: &OwnedHandle, level: WELL_KNOWN_SID_TYPE) -> io::Result<()> {
    let mut level = sid(level)?;
    let label = TOKEN_MANDATORY_LABEL {
        Label: SID_AND_ATTRIBUTES {
            Sid: level.as_mut_ptr().cast(),
            Attributes: SE_GROUP_INTEGRITY as u32,
        },
    };
    let size = (size_of_val(&label) + size_of_val(&level)) as u32;
    // SAFETY: the system only reads the label, and the level that it points to.
    check(unsafe {
        SetTokenInformation(
            raw(token),
            TokenIntegrityLevel,
            (&raw const label).cast(),
            size,
        )
    })
}

/// The user and the groups of a token, as the system wrote them.
struct Members {
    user: Vec<u64>,
    groups: Vec<u64>,
}

impl Members {
    fn of(token: &OwnedHandle) -> io::Result<Self> {
        let read = |what| {
            let mut size = 0;
            // SAFETY: the system writes no more than it is told, first only the size.
            unsafe {
                GetTokenInformation(raw(token), what, null_mut(), 0, &mut size);
                let mut all = vec![0_u64; (size as usize).div_ceil(8)];
                let to = all.as_mut_ptr().cast();
                check(GetTokenInformation(raw(token), what, to, size, &mut size))?;
                Ok::<_, io::Error>(all)
            }
        };
        Ok(Self {
            user: read(TokenUser)?,
            groups: read(TokenGroups)?,
        })
    }

    /// They point to `self`.
    fn all(&self) -> Vec<SID_AND_ATTRIBUTES> {
        // SAFETY: the system wrote these, with as many groups as it says.
        let (user, groups) = unsafe {
            let user = (*self.user.as_ptr().cast::<TOKEN_USER>()).User;
            let groups = self.groups.as_ptr().cast::<TOKEN_GROUPS>();
            let first = (&raw const (*groups).Groups).cast::<SID_AND_ATTRIBUTES>();
            (
                user,
                std::slice::from_raw_parts(first, (*groups).GroupCount as usize),
            )
        };
        let groups = groups.iter().filter(|group| {
            // The integrity is among them, but is none.
            group.Attributes & SE_GROUP_INTEGRITY as u32 == 0
        });
        let all = groups.chain([&user]);
        all.map(|member| SID_AND_ATTRIBUTES {
            Sid: member.Sid,
            Attributes: 0,
        })
        .collect()
    }
}

/// 68 bytes, the most that one can have.
type Sid = [u32; 17];

fn sid(which: WELL_KNOWN_SID_TYPE) -> io::Result<Sid> {
    let mut sid: Sid = [0; 17];
    let mut size = size_of_val(&sid) as u32;
    let to: PSID = sid.as_mut_ptr().cast();
    // SAFETY: the system writes no more than this size.
    check(unsafe { CreateWellKnownSid(which, null_mut(), to, &mut size) })?;
    Ok(sid)
}

fn job() -> io::Result<OwnedHandle> {
    // SAFETY: the system returns a new handle, or null. Zeros are valid limits, and it
    // reads only as much as it is told.
    unsafe {
        let job = CreateJobObjectW(null(), null());
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = OwnedHandle::from_raw_handle(job);
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
            | JOB_OBJECT_LIMIT_PROCESS_MEMORY
            | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
        limits.BasicLimitInformation.ActiveProcessLimit = 1;
        limits.ProcessMemoryLimit = super::MEMORY as usize;
        check(SetInformationJobObject(
            raw(&job),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        ))?;
        Ok(job)
    }
}

/// How to read from it, and how to write to it.
fn pipe() -> io::Result<(OwnedHandle, OwnedHandle)> {
    let (mut from, mut to) = (null_mut(), null_mut());
    // SAFETY: the system writes two new handles.
    unsafe {
        check(CreatePipe(&mut from, &mut to, null(), 1 << 16))?;
        Ok((
            OwnedHandle::from_raw_handle(from),
            OwnedHandle::from_raw_handle(to),
        ))
    }
}

/// What a new process gets besides its usual settings.
struct Attributes<'a> {
    list: Vec<usize>,
    values: PhantomData<&'a ()>,
}

impl<'a> Attributes<'a> {
    fn new(count: u32) -> io::Result<Self> {
        let mut size = 0;
        // SAFETY: first, the system only says how much space it needs.
        unsafe {
            InitializeProcThreadAttributeList(null_mut(), count, 0, &mut size);
            let mut list = vec![0_usize; size.div_ceil(size_of::<usize>())];
            let to = list.as_mut_ptr().cast();
            check(InitializeProcThreadAttributeList(to, count, 0, &mut size))?;
            let values = PhantomData;
            Ok(Self { list, values })
        }
    }

    fn list(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.list.as_mut_ptr().cast()
    }

    /// The list only points to the value.
    fn set<T>(&mut self, which: u32, value: &'a T) -> io::Result<()> {
        let (place, size) = (std::ptr::from_ref(value).cast::<c_void>(), size_of::<T>());
        // SAFETY: the value has that size, and outlives the list.
        check(unsafe {
            let which = which as usize;
            UpdateProcThreadAttribute(self.list(), 0, which, place, size, null_mut(), null())
        })
    }
}

impl Drop for Attributes<'_> {
    fn drop(&mut self) {
        // SAFETY: the list was made in `new`.
        unsafe { DeleteProcThreadAttributeList(self.list()) }
    }
}

/// The parts one after the other, with a zero at the end.
fn wide(parts: &[&OsStr]) -> Vec<u16> {
    let text = parts.iter().flat_map(|part| part.encode_wide());
    text.chain([0]).collect()
}

fn raw(handle: &OwnedHandle) -> HANDLE {
    handle.as_raw_handle()
}

fn check(result: BOOL) -> io::Result<()> {
    match result {
        0 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}

/// A screen of its own, which nobody sees and where no other window is. On that of the
/// player, the process could take pictures of everything.
struct Desktop {
    handle: HDESK,
    name: Vec<u16>,
}

// SAFETY: every thread may close it.
unsafe impl Send for Desktop {}

impl Desktop {
    fn new() -> io::Result<Self> {
        let name = wide(&[format!("isotope-scripts-{}", std::process::id()).as_ref()]);
        // Everybody and every app may use it, even with a low integrity.
        let rules = wide(&["D:(A;;GA;;;WD)(A;;GA;;;AC)S:(ML;;NW;;;LW)".as_ref()]);
        let mut descriptor = null_mut();
        // SAFETY: both texts end with a zero, and the rules are freed once, after the call
        // that reads them.
        unsafe {
            check(ConvertStringSecurityDescriptorToSecurityDescriptorW(
                rules.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                null_mut(),
            ))?;
            let rules = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor,
                bInheritHandle: 0,
            };
            let handle = CreateDesktopW(name.as_ptr(), null(), null(), 0, GENERIC_ALL, &rules);
            let error = io::Error::last_os_error();
            LocalFree(descriptor);
            match handle.is_null() {
                true => Err(error),
                false => Ok(Self { handle, name }),
            }
        }
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        // SAFETY: it was opened in `new`.
        unsafe { CloseDesktop(self.handle) };
    }
}

/// More that has to do with windows, such as shutting down the computer. Its token and its
/// desktop refuse this as well, so it doesn't matter if Windows refuses this limit, which
/// it may do if the game is in a job too.
fn forbid_windows(job: &OwnedHandle) {
    let all = JOBOBJECT_BASIC_UI_RESTRICTIONS {
        // Older ones don't know that for input methods.
        UIRestrictionsClass: JOB_OBJECT_UILIMIT_ALL & !JOB_OBJECT_UILIMIT_IME,
    };
    let (place, size) = ((&raw const all).cast(), size_of_val(&all) as u32);
    // SAFETY: the system reads only as much as it is told.
    unsafe { SetInformationJobObject(raw(job), JobObjectBasicUIRestrictions, place, size) };
}

/// Where the number of threads that load libraries is in `RTL_USER_PROCESS_PARAMETERS`, on
/// 64 bits. Microsoft doesn't document it, but it has not moved since Windows 10 began.
const LOADER_THREADS: usize = 0x40c;

/// Windows loads libraries with several threads. Only the first has the token for it, so the
/// others would find none of those that are not in memory already. If Windows ever changes
/// this, the process does not start, and is as restricted as before.
fn load_with_one_thread(process: &OwnedHandle) -> io::Result<()> {
    if cfg!(not(target_pointer_width = "64")) {
        return Err(io::ErrorKind::Unsupported.into());
    }
    // SAFETY: every buffer has the size that the system is told. What it writes to is only
    // a number of the other process, which does not run yet.
    unsafe {
        let mut about: PROCESS_BASIC_INFORMATION = zeroed();
        let (to, size) = ((&raw mut about).cast(), size_of_val(&about) as u32);
        let result =
            NtQueryInformationProcess(raw(process), ProcessBasicInformation, to, size, null_mut());
        if result != 0 {
            return Err(io::Error::other(format!("no information: {result:#x}")));
        }
        let read = |place: usize, to: *mut c_void, size: usize| {
            check(ReadProcessMemory(
                raw(process),
                place as *const c_void,
                to,
                size,
                null_mut(),
            ))
        };
        let mut parameters = 0_usize;
        let place = about.PebBaseAddress as usize + offset_of!(PEB, ProcessParameters);
        read(
            place,
            (&raw mut parameters).cast(),
            size_of_val(&parameters),
        )?;
        // They begin with their size.
        let mut length = 0_u32;
        read(parameters, (&raw mut length).cast(), size_of_val(&length))?;
        let count = 1_u32;
        if (length as usize) < LOADER_THREADS + size_of_val(&count) {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let place = (parameters + LOADER_THREADS) as *const c_void;
        let (from, size) = ((&raw const count).cast(), size_of_val(&count));
        check(WriteProcessMemory(
            raw(process),
            place,
            from,
            size,
            null_mut(),
        ))
    }
}
