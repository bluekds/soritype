use super::*;
use std::{
    ffi::{OsStr, OsString},
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Security::Cryptography::*,
    System::{JobObjects::*, Threading::*},
};

pub(super) fn secret() -> Result<String> {
    let mut bytes = [0; 24];
    ensure!(
        unsafe {
            BCryptGenRandom(
                null_mut(),
                bytes.as_mut_ptr(),
                bytes.len() as _,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        } == 0
    );
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain([0]).collect()
}
fn environment(root: &Path, key: &str) -> Result<Vec<(OsString, OsString)>> {
    let mut vars: Vec<_> = std::env::vars_os()
        .filter(|(n, _)| {
            let n = n.to_string_lossy().to_ascii_uppercase();
            !(n.starts_with("LLAMA_")
                || n.starts_with("GGML_")
                || n.contains("PROXY")
                || n == "PATH")
        })
        .collect();
    vars.push((
        "PATH".into(),
        std::env::join_paths([
            root.with_file_name("runtime"),
            PathBuf::from(std::env::var_os("SystemRoot").context("SystemRoot")?).join("System32"),
        ])?,
    ));
    vars.push(("LLAMA_API_KEY".into(), key.into()));
    vars.sort_by_key(|(n, _)| n.to_ascii_uppercase());
    Ok(vars)
}
fn check(ok: i32) -> Result<()> {
    if ok == 0 {
        let e = std::io::Error::last_os_error();
        if matches!(e.raw_os_error(), Some(4551 | 577 | 1260 | 5)) {
            bail!("{} ({e})", crate::text::mt_blocked())
        }
        return Err(e.into());
    }
    Ok(())
}
fn job() -> Result<OwnedHandle> {
    unsafe {
        let h = CreateJobObjectW(null(), null());
        check((!h.is_null()) as i32)?;
        let job = OwnedHandle::from_raw_handle(h);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        check(SetInformationJobObject(
            h,
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            size_of_val(&limits) as _,
        ))?;
        Ok(job)
    }
}
fn exe(root: &Path) -> Result<PathBuf> {
    ensure!(root.is_absolute());
    Ok(root.join(ENGINE).join("llama-server.exe"))
}
pub(super) fn devices(root: &Path, cancel: &Cancel) -> Result<String> {
    let (read, write) = std::io::pipe()?;
    let child = Server::spawn(root, "--list-devices", "", Some(write))?;
    let (tx, output) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let mut bytes = vec![];
        let _ = tx.send(read.take(65536).read_to_end(&mut bytes).map(|_| bytes));
    });
    let end = Instant::now() + Duration::from_secs(10);
    while child.running_after(100) {
        cancel.check()?;
        remaining(end)?;
    }
    let mut code = 0;
    check(unsafe { GetExitCodeProcess(child.process.as_raw_handle(), &mut code) })?;
    ensure!(code == 0);
    drop(child);
    // A process started elsewhere at the same moment can keep the pipe open.
    let bytes = output.recv_timeout(Duration::from_secs(2))??;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
struct Attributes(Vec<usize>);
impl Attributes {
    fn new(count: u32) -> Result<Self> {
        let mut bytes = 0;
        unsafe {
            InitializeProcThreadAttributeList(null_mut(), count, 0, &mut bytes);
            ensure!(bytes > 0);
            let mut storage = vec![0usize; bytes.div_ceil(size_of::<usize>())];
            check(InitializeProcThreadAttributeList(
                storage.as_mut_ptr().cast(),
                count,
                0,
                &mut bytes,
            ))?;
            Ok(Self(storage))
        }
    }
    fn set(&mut self, id: u32, value: &HANDLE) -> Result<()> {
        // Both handles remain live through CreateProcessW.
        check(unsafe {
            UpdateProcThreadAttribute(
                self.0.as_mut_ptr().cast(),
                0,
                id as _,
                (value as *const HANDLE).cast(),
                size_of::<HANDLE>(),
                null_mut(),
                null(),
            )
        })
    }
}
impl Drop for Attributes {
    fn drop(&mut self) {
        unsafe { DeleteProcThreadAttributeList(self.0.as_mut_ptr().cast()) }
    }
}
pub(super) struct Server {
    job: OwnedHandle,
    process: OwnedHandle,
}
impl Server {
    pub(super) fn start(root: &Path, args: &str, key: &str) -> Result<Self> {
        Self::spawn(root, args, key, None)
    }
    fn spawn(
        root: &Path,
        args: &str,
        key: &str,
        output: Option<std::io::PipeWriter>,
    ) -> Result<Self> {
        let path = exe(root)?;
        let mut command = wide(OsStr::new(&format!("\"{}\" {args}", path.display())));
        let mut env = Vec::new();
        for (mut name, value) in environment(root, key)? {
            name.push("=");
            name.push(value);
            env.extend(wide(&name))
        }
        env.push(0);
        let job = job()?;
        // Attach at creation so even termination during launch cannot orphan a child.
        let inherit = output.is_some();
        let job_handle = job.as_raw_handle();
        let pipe = output
            .as_ref()
            .map_or(null_mut(), AsRawHandle::as_raw_handle);
        let mut attrs = Attributes::new(1 + u32::from(inherit))?;
        attrs.set(PROC_THREAD_ATTRIBUTE_JOB_LIST, &job_handle)?;
        if inherit {
            check(unsafe { SetHandleInformation(pipe, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) })?;
            attrs.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &pipe)?;
        }
        let startup = STARTUPINFOEXW {
            StartupInfo: STARTUPINFOW {
                cb: size_of::<STARTUPINFOEXW>() as _,
                dwFlags: STARTF_USESTDHANDLES,
                hStdOutput: pipe,
                hStdError: pipe,
                ..Default::default()
            },
            lpAttributeList: attrs.0.as_mut_ptr().cast(),
        };
        let mut pi = PROCESS_INFORMATION::default();
        unsafe {
            check(CreateProcessW(
                wide(path.as_os_str()).as_ptr(),
                command.as_mut_ptr(),
                null(),
                null(),
                inherit.into(),
                EXTENDED_STARTUPINFO_PRESENT | CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT,
                env.as_ptr().cast(),
                wide(root.join(ENGINE).as_os_str()).as_ptr(),
                &startup.StartupInfo,
                &mut pi,
            ))?;
            let process = OwnedHandle::from_raw_handle(pi.hProcess);
            drop(OwnedHandle::from_raw_handle(pi.hThread));
            Ok(Self { process, job })
        }
    }
    pub(super) fn alive(&self) -> bool {
        self.running_after(0)
    }
    pub(super) fn running_after(&self, ms: u32) -> bool {
        unsafe { WaitForSingleObject(self.process.as_raw_handle(), ms) == WAIT_TIMEOUT }
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        unsafe {
            TerminateJobObject(self.job.as_raw_handle(), 0);
            WaitForSingleObject(self.process.as_raw_handle(), 5000);
        }
    }
}

#[cfg(test)]
impl Server {
    pub(super) fn handle(&self) -> OwnedHandle {
        self.process.try_clone().unwrap()
    }
    pub(super) fn kill(&self) {
        unsafe {
            assert_ne!(TerminateProcess(self.process.as_raw_handle(), 1), 0);
            WaitForSingleObject(self.process.as_raw_handle(), 5000);
        }
    }
}
