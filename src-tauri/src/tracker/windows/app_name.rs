use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};

static NAME_CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

fn get_cache() -> &'static Mutex<HashMap<String, String>> {
    NAME_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn resolve_friendly_name(exe_path: &Path) -> String {
    let path_str = exe_path.to_string_lossy().into_owned();
    
    if let Ok(cache) = get_cache().lock() {
        if let Some(cached_name) = cache.get(&path_str) {
            return cached_name.clone();
        }
    }

    let mut result_name = String::new();

    // Convert to UTF-16 null-terminated
    let wide_path: Vec<u16> = exe_path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();

    unsafe {
        let mut handle = 0;
        let size = GetFileVersionInfoSizeW(wide_path.as_ptr(), &mut handle);
        if size > 0 {
            let mut buffer: Vec<u8> = vec![0; size as usize];
            if GetFileVersionInfoW(wide_path.as_ptr(), 0, size, buffer.as_mut_ptr() as *mut _) != 0 {
                
                // Query translation table
                let mut trans_ptr = std::ptr::null_mut();
                let mut trans_len = 0;
                let trans_query: Vec<u16> = OsStr::new("\\VarFileInfo\\Translation")
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                
                if VerQueryValueW(
                    buffer.as_ptr() as *const _,
                    trans_query.as_ptr(),
                    &mut trans_ptr,
                    &mut trans_len,
                ) != 0 && trans_len >= 4 {
                    
                    // The trans_ptr points to an array of pairs of 16-bit words: (language_id, codepage)
                    let lang_cp = trans_ptr as *const u32;
                    let lang_cp_val = *lang_cp;
                    
                    let lang_id = (lang_cp_val & 0xFFFF) as u16;
                    let codepage = (lang_cp_val >> 16) as u16;

                    let subblock_query = format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", lang_id, codepage);
                    let subblock_wide: Vec<u16> = OsStr::new(&subblock_query)
                        .encode_wide()
                        .chain(std::iter::once(0))
                        .collect();

                    let mut desc_ptr = std::ptr::null_mut();
                    let mut desc_len = 0;
                    
                    if VerQueryValueW(
                        buffer.as_ptr() as *const _,
                        subblock_wide.as_ptr(),
                        &mut desc_ptr,
                        &mut desc_len,
                    ) != 0 && desc_len > 0 {
                        let desc_slice = std::slice::from_raw_parts(desc_ptr as *const u16, desc_len as usize);
                        
                        let mut desc_str = String::from_utf16_lossy(desc_slice);
                        // Remove null terminator if present
                        if desc_str.ends_with('\0') {
                            desc_str.pop();
                        }
                        desc_str = desc_str.trim().to_string();
                        if !desc_str.is_empty() {
                            result_name = desc_str;
                        }
                    }
                }
            }
        }
    }

    if result_name.is_empty() {
        result_name = exe_path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
    }

    if let Ok(mut cache) = get_cache().lock() {
        cache.insert(path_str, result_name.clone());
    }

    result_name
}
