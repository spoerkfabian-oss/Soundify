//! Keeps the plugin's code in memory until the DAW ends. The system's file window runs on a
//! thread of its own and can still be open when the DAW removes the plugin; without its
//! code, that thread would crash the DAW.
//!
//! On Linux the linker does it (`build.rs`).

/// Call before the interface opens. More calls change nothing.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn stay_loaded() {
    use windows_sys::Win32::System::LibraryLoader::{
        GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_PIN,
    };
    let mut module = std::ptr::null_mut();
    // SAFETY: with this flag the second argument is not read as a name; it may be any address
    // inside the module, such as this function's. `module` is a valid place for the result.
    // If the call fails, everything stays as it was.
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
            stay_loaded as fn() as *const u16,
            &mut module,
        );
    }
}

/// Call before the interface opens. More calls change nothing.
#[cfg(not(windows))]
pub fn stay_loaded() {}
