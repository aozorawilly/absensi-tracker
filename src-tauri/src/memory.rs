pub fn start_memory_trimmer() {
    #[cfg(target_os = "windows")]
    {
        use std::time::Duration;
        use std::thread;
        use crate::logging::log_event;

        thread::spawn(move || {
        log_event("[Memory] Starting periodic memory trimmer (30s interval)");
        loop {
            thread::sleep(Duration::from_secs(30));
            unsafe {
                use windows_sys::Win32::System::ProcessStatus::EmptyWorkingSet;
                use windows_sys::Win32::System::Threading::GetCurrentProcess;
                
                // Trims the working set of the main Rust process.
                // This forces Windows to page out unused memory, drastically reducing
                // the "Active private working set" reported in Task Manager.
                EmptyWorkingSet(GetCurrentProcess());
            }
        }
        });
    }
}