//! Windows WASAPI session probe plus process image-name lookup.

use meetcc_core::Pid;

use crate::apps::AppCatalog;
use crate::error::DetectorError;
use crate::observation::Observation;
use crate::probe::MeetingProbe;
use crate::windows_parse::hit_from_process;

/// Polls WASAPI capture sessions and maps PIDs to image names.
#[derive(Debug)]
pub struct WindowsProbe {
    catalog: AppCatalog,
}

impl WindowsProbe {
    /// Create a probe.
    #[must_use]
    pub fn new(catalog: AppCatalog) -> Self {
        Self { catalog }
    }
}

impl MeetingProbe for WindowsProbe {
    fn observe(&mut self) -> Result<Observation, DetectorError> {
        let sessions = active_capture_pids()?;
        for pid in sessions {
            if let Some(path) = process_image_path(pid) {
                if let Some(hit) = hit_from_process(&self.catalog, pid, &path) {
                    return Ok(Observation {
                        hit: Some(hit),
                        frontmost: None,
                    });
                }
            }
        }
        Ok(Observation::default())
    }
}

fn active_capture_pids() -> Result<Vec<Pid>, DetectorError> {
    wasapi_capture_pids()
}

fn process_image_path(pid: Pid) -> Option<String> {
    query_process_image(pid)
}

#[cfg(target_os = "windows")]
fn wasapi_capture_pids() -> Result<Vec<Pid>, DetectorError> {
    use windows::Win32::Media::Audio::{
        eCapture, eConsole, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
        MMDeviceEnumerator,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
    };

    // SAFETY: COM initialization is required before creating WASAPI enumerators.
    // A second call on the same thread returns S_FALSE, which we treat as success.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };

    // SAFETY: MMDeviceEnumerator is a registered COM class; CLSCTX_ALL is valid.
    let enumerator: IMMDeviceEnumerator = unsafe {
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            .map_err(|err| DetectorError::Platform(err.to_string()))?
    };
    // SAFETY: enumerator is a valid IMMDeviceEnumerator from CoCreateInstance.
    let device = unsafe {
        enumerator
            .GetDefaultAudioEndpoint(eCapture, eConsole)
            .map_err(|err| DetectorError::Platform(err.to_string()))?
    };
    // SAFETY: device is a live IMMDevice; IAudioSessionManager2 is the documented activation interface.
    let manager: IAudioSessionManager2 = unsafe {
        device
            .Activate(CLSCTX_ALL, None)
            .map_err(|err| DetectorError::Platform(err.to_string()))?
    };
    // SAFETY: manager is a live IAudioSessionManager2.
    let session_enum = unsafe {
        manager
            .GetSessionEnumerator()
            .map_err(|err| DetectorError::Platform(err.to_string()))?
    };
    // SAFETY: session enumerator is valid.
    let count = unsafe {
        session_enum
            .GetCount()
            .map_err(|err| DetectorError::Platform(err.to_string()))?
    };
    let mut pids = Vec::new();
    for index in 0..count {
        // SAFETY: index is in 0..count from GetCount.
        let control = unsafe {
            session_enum
                .GetSession(index)
                .map_err(|err| DetectorError::Platform(err.to_string()))?
        };
        let control2: IAudioSessionControl2 = control
            .cast()
            .map_err(|err| DetectorError::Platform(err.to_string()))?;
        // SAFETY: control2 is a live IAudioSessionControl2.
        let pid = unsafe { control2.GetProcessId().unwrap_or(0) };
        if pid != 0 {
            pids.push(Pid::new(pid));
        }
    }
    Ok(pids)
}

#[cfg(target_os = "windows")]
fn query_process_image(pid: Pid) -> Option<String> {
    use windows::Win32::Foundation::{CloseHandle, MAX_PATH};
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };

    // SAFETY: OpenProcess with QUERY_LIMITED_INFORMATION is the documented way to inspect another process.
    let handle =
        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid.get()) }.ok()?;
    let mut buf = [0u16; MAX_PATH as usize];
    let mut size = u32::try_from(buf.len()).unwrap_or(MAX_PATH);
    // SAFETY: handle is a live process handle; buf is a valid UTF-16 buffer of `size` units.
    let ok = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
    };
    // SAFETY: handle was returned by OpenProcess and is closed once.
    let _ = unsafe { CloseHandle(handle) };
    if ok.is_err() {
        return None;
    }
    let len = usize::try_from(size).unwrap_or(0);
    Some(String::from_utf16_lossy(&buf[..len]))
}
