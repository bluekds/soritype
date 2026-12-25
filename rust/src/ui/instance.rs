use super::*;
use windows_sys::Win32::System::Threading::*;
pub struct Handle(pub HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
pub fn event(name: &str, manual: bool) -> Result<Handle> {
    let h = unsafe { CreateEventW(null(), manual.into(), 0, wide(name).as_ptr()) };
    ensure!(!h.is_null(), crate::text::cannot_create_event());
    Ok(Handle(h))
}
pub fn signal(name: &str) -> bool {
    unsafe {
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, wide(name).as_ptr());
        if h.is_null() {
            return false;
        }
        let h = Handle(h);
        if name == REQUEST {
            AllowSetForegroundWindow(ASFW_ANY);
        }
        SetEvent(h.0) != 0
    }
}
pub struct Wait {
    wait: HANDLE,
    _event: Handle,
    pub ready: Handle,
}
unsafe extern "system" fn wake(ctx: *mut std::ffi::c_void, _: bool) {
    unsafe {
        PostMessageW(ctx, SHOW, 0, 0);
    }
}
impl Wait {
    pub(super) fn register(hwnd: HWND, show: &str, ready: &str) -> Result<Self> {
        unsafe {
            let evt = event(show, false)?;
            let ready = event(ready, true)?;
            ensure!(ResetEvent(ready.0) != 0);
            let mut wait = null_mut();
            ensure!(
                RegisterWaitForSingleObject(
                    &mut wait,
                    evt.0,
                    Some(wake),
                    hwnd,
                    INFINITE,
                    WT_EXECUTEDEFAULT
                ) != 0,
                crate::text::cannot_register_settings_event()
            );
            Ok(Self {
                wait,
                _event: evt,
                ready,
            })
        }
    }
    pub fn mark(&self) -> Result<()> {
        #[cfg(feature = "install-test")]
        std::hint::black_box("SORITYPE_INSTALL_TEST_NO_READY");
        #[cfg(not(feature = "install-test"))]
        ensure!(
            unsafe { SetEvent(self.ready.0) } != 0,
            crate::text::cannot_signal_readiness()
        );
        Ok(())
    }
}
impl Drop for Wait {
    fn drop(&mut self) {
        unsafe {
            UnregisterWaitEx(self.wait, INVALID_HANDLE_VALUE);
            ResetEvent(self.ready.0);
        }
    }
}
