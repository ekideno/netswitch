use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

/// Balances `CoInitializeEx`/`CoUninitialize`. When COM is already initialized
/// on the calling thread with a different apartment model, the call still
/// succeeds but must not be paired with `CoUninitialize`.
pub(crate) struct ComGuard {
    should_uninitialize: bool,
}

impl ComGuard {
    pub(crate) fn initialize() -> Result<Self, String> {
        let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };

        if result == RPC_E_CHANGED_MODE {
            // COM is already initialized on this thread in another mode. WMI
            // and ICS can still be used, but we do not own the initialization.
            return Ok(Self {
                should_uninitialize: false,
            });
        }

        if result.is_err() {
            return Err(format!("CoInitializeEx failed: {result}"));
        }

        // S_OK or S_FALSE (already initialized on this thread).
        Ok(Self {
            should_uninitialize: true,
        })
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninitialize {
            unsafe {
                CoUninitialize();
            }
        }
    }
}
