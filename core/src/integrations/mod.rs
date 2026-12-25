// things outside Cadenza that follow what's playing, discord's status and the scrobble sites

pub mod discord;
pub mod scrobble;
pub mod scrobble_queue;
pub mod spotify;

fn is_web_url(url: &str) -> bool {
    if url.contains('\0') {
        return false;
    }
    url.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://"))
        || url.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("http://"))
}

#[cfg(target_os = "windows")]
fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

// ShellExecuteW passes the url straight to the browser instead of going through cmd.exe, which splits query strings on `&`
#[cfg(target_os = "windows")]
fn open_windows(url: &str) -> bool {
    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut core::ffi::c_void, co_init: u32) -> i32;
        fn CoUninitialize();
    }
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: *mut core::ffi::c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show_cmd: i32,
        ) -> isize;
    }
    const COINIT_APARTMENTTHREADED: u32 = 0x2;
    const COINIT_DISABLE_OLE1DDE: u32 = 0x4;
    const S_OK: i32 = 0;
    const S_FALSE: i32 = 1;
    const SW_SHOWNORMAL: i32 = 1;

    // Last.fm auth calls this from a Tokio worker thread, and ShellExecuteW expects COM on the calling thread for modern/MSIX browsers
    let com_hr = unsafe { CoInitializeEx(core::ptr::null_mut(), COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    let op = wide_null("open");
    let target = wide_null(url);
    let result = unsafe {
        ShellExecuteW(
            core::ptr::null_mut(),
            op.as_ptr(),
            target.as_ptr(),
            core::ptr::null(),
            core::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if com_hr == S_OK || com_hr == S_FALSE {
        unsafe { CoUninitialize() };
    }
    // shell32 reports success with any value greater than 32
    result > 32
}

#[cfg(target_os = "android")]
fn open_android(url: &str) -> bool {
    use jni::objects::{JObject, JValue};
    let ctx = ndk_context::android_context();
    let vm = match unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) } {
        Ok(vm) => vm,
        Err(_) => return false,
    };
    let Ok(mut env) = vm.attach_current_thread() else {
        return false;
    };
    // Wrap the global NativeActivity pointer in ManuallyDrop so Drop never deletes Android's global ref
    let activity = std::mem::ManuallyDrop::new(unsafe { JObject::from_raw(ctx.context().cast()) });
    let Ok(action_view) = env.new_string("android.intent.action.VIEW") else {
        return false;
    };
    let Ok(url_jstr) = env.new_string(url) else {
        return false;
    };
    let Ok(uri_val) = env.call_static_method(
        "android/net/Uri",
        "parse",
        "(Ljava/lang/String;)Landroid/net/Uri;",
        &[JValue::Object(&url_jstr)],
    ) else {
        let _ = env.exception_clear();
        return false;
    };
    let Ok(uri_obj) = uri_val.l() else {
        return false;
    };
    let Ok(intent) = env.new_object(
        "android/content/Intent",
        "(Ljava/lang/String;Landroid/net/Uri;)V",
        &[JValue::Object(&action_view), JValue::Object(&uri_obj)],
    ) else {
        let _ = env.exception_clear();
        return false;
    };
    // FLAG_ACTIVITY_NEW_TASK (0x10000000) so startActivity works reliably from background tokio threads
    let _ = env.call_method(
        &intent,
        "addFlags",
        "(I)Landroid/content/Intent;",
        &[JValue::Int(0x1000_0000)],
    );
    let res = env.call_method(
        &*activity,
        "startActivity",
        "(Landroid/content/Intent;)V",
        &[JValue::Object(&intent)],
    );
    if res.is_err() {
        let _ = env.exception_clear();
        return false;
    }
    true
}

// Brings Cadenza back to the foreground on Android right after an OAuth browser callback completes
pub fn bring_to_front() {
    #[cfg(target_os = "android")]
    {
        use jni::objects::{JObject, JValue};
        let ctx = ndk_context::android_context();
        let Ok(vm) = (unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) }) else { return };
        let Ok(mut env) = vm.attach_current_thread() else { return };
        let activity = std::mem::ManuallyDrop::new(unsafe { JObject::from_raw(ctx.context().cast()) });
        let Ok(pm_val) = env.call_method(&*activity, "getPackageManager", "()Landroid/content/pm/PackageManager;", &[]) else {
            let _ = env.exception_clear();
            return;
        };
        let Ok(pm) = pm_val.l() else { return };
        let Ok(pkg_val) = env.call_method(&*activity, "getPackageName", "()Ljava/lang/String;", &[]) else {
            let _ = env.exception_clear();
            return;
        };
        let Ok(pkg) = pkg_val.l() else { return };
        let Ok(intent_val) = env.call_method(
            &pm,
            "getLaunchIntentForPackage",
            "(Ljava/lang/String;)Landroid/content/Intent;",
            &[JValue::Object(&pkg)],
        ) else {
            let _ = env.exception_clear();
            return;
        };
        let Ok(intent) = intent_val.l() else { return };
        if intent.is_null() {
            return;
        }
        // FLAG_ACTIVITY_NEW_TASK (0x10000000) | FLAG_ACTIVITY_SINGLE_TOP (0x20000000) | FLAG_ACTIVITY_REORDER_TO_FRONT (0x00020000)
        let _ = env.call_method(
            &intent,
            "addFlags",
            "(I)Landroid/content/Intent;",
            &[JValue::Int(0x3002_0000)],
        );
        let _ = env.call_method(
            &*activity,
            "startActivity",
            "(Landroid/content/Intent;)V",
            &[JValue::Object(&intent)],
        );
        let _ = env.exception_clear();
    }
}

// opens a link in the person's own browser
pub fn open_in_browser(url: &str) -> bool {
    if !is_web_url(url) {
        return false;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(url).spawn().is_ok()
    }
    #[cfg(target_os = "windows")]
    {
        open_windows(url)
    }
    #[cfg(target_os = "android")]
    {
        open_android(url)
    }
    #[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
    {
        std::process::Command::new("xdg-open").arg(url).spawn().is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_url_check_keeps_multi_param_links_and_blocks_non_web_targets() {
        assert!(is_web_url("https://www.last.fm/api/auth/?api_key=abc&token=xyz"));
        assert!(is_web_url("http://example.com/a?b=1&c=2"));
        assert!(!is_web_url(""));
        assert!(!is_web_url("file:///C:/Windows/System32/calc.exe"));
        assert!(!is_web_url("cmd.exe"));
        assert!(!is_web_url("https://example.com/\0evil"));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn wide_encoding_preserves_ampersand_query_params() {
        let url = "https://www.last.fm/api/auth/?api_key=abc&token=xyz";
        let wide = wide_null(url);
        assert_eq!(wide.last(), Some(&0));
        let decoded = String::from_utf16(&wide[..wide.len() - 1]).unwrap();
        assert_eq!(decoded, url);
    }
}
