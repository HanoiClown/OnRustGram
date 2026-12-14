//! Cross-platform "Launch OnRustGram at system startup" helper.
//!
//! - **Windows**: writes/removes `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\OnRustGram`
//!   using `reg.exe` with `CREATE_NO_WINDOW` (zero admin/UAC required).
//! - **Linux**: writes/removes `$XDG_CONFIG_HOME/autostart/onrustgram.desktop`
//!   (defaults to `~/.config/autostart/onrustgram.desktop`).
//! - **macOS**: writes/removes `~/Library/LaunchAgents/org.onrustgram.desktop.plist`.

#[cfg(any(target_os = "linux", target_os = "macos", test))]
use std::path::Path;

#[cfg(any(target_os = "linux", test))]
pub fn format_linux_desktop_entry(exe_path: &Path) -> String {
    let exe = exe_path.to_string_lossy();
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=OnRustGram\n\
         Comment=Pure Rust Telegram Desktop Client\n\
         Exec=\"{exe}\"\n\
         Icon=onrustgram\n\
         Terminal=false\n\
         Categories=Network;InstantMessaging;Chat;\n\
         StartupWMClass=OnRustGram\n\
         X-GNOME-Autostart-enabled=true\n"
    )
}

#[cfg(any(target_os = "macos", test))]
pub fn format_macos_launch_agent(exe_path: &Path) -> String {
    let exe = exe_path
        .to_string_lossy()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
             <key>Label</key>\n\
             <string>org.onrustgram.desktop</string>\n\
             <key>ProgramArguments</key>\n\
             <array>\n\
                 <string>{exe}</string>\n\
             </array>\n\
             <key>RunAtLoad</key>\n\
             <true/>\n\
             <key>KeepAlive</key>\n\
             <false/>\n\
         </dict>\n\
         </plist>\n"
    )
}

#[cfg(target_os = "windows")]
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

    if enabled {
        let exe = std::env::current_exe().map_err(|e| format!("Cannot locate executable: {e}"))?;
        let val = format!("\"{}\"", exe.display());
        let out = std::process::Command::new("reg")
            .args(["add", RUN_KEY, "/v", "OnRustGram", "/t", "REG_SZ", "/d", &val, "/f"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("Failed to update Windows Registry: {e}"))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
    } else {
        let _ = std::process::Command::new("reg")
            .args(["delete", RUN_KEY, "/v", "OnRustGram", "/f"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    }
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let config_root = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config"))
        })
        .ok_or_else(|| "Cannot determine ~/.config directory".to_string())?;
    let autostart_dir = config_root.join("autostart");
    let desktop_path = autostart_dir.join("onrustgram.desktop");

    if enabled {
        let exe = std::env::current_exe().map_err(|e| format!("Cannot locate executable: {e}"))?;
        std::fs::create_dir_all(&autostart_dir)
            .map_err(|e| format!("Failed to create autostart directory: {e}"))?;
        std::fs::write(&desktop_path, format_linux_desktop_entry(&exe))
            .map_err(|e| format!("Failed to write desktop entry: {e}"))?;
    } else if desktop_path.exists() {
        let _ = std::fs::remove_file(&desktop_path);
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| "Cannot determine HOME directory".to_string())?;
    let agents_dir = home.join("Library").join("LaunchAgents");
    let plist_path = agents_dir.join("org.onrustgram.desktop.plist");

    if enabled {
        let exe = std::env::current_exe().map_err(|e| format!("Cannot locate executable: {e}"))?;
        std::fs::create_dir_all(&agents_dir)
            .map_err(|e| format!("Failed to create LaunchAgents directory: {e}"))?;
        std::fs::write(&plist_path, format_macos_launch_agent(&exe))
            .map_err(|e| format!("Failed to write LaunchAgent plist: {e}"))?;
    } else if plist_path.exists() {
        let _ = std::fs::remove_file(&plist_path);
    }
    Ok(())
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
pub fn set_autostart(_enabled: bool) -> Result<(), String> {
    Err("Autostart is not supported on this OS.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_desktop_entry_contains_exec_and_autostart() {
        let entry = format_linux_desktop_entry(Path::new("/usr/bin/OnRustGram"));
        assert!(entry.contains("[Desktop Entry]"));
        assert!(entry.contains("Exec=\"/usr/bin/OnRustGram\""));
        assert!(entry.contains("X-GNOME-Autostart-enabled=true"));
    }

    #[test]
    fn macos_launch_agent_plist_escapes_xml_and_sets_run_at_load() {
        let plist = format_macos_launch_agent(Path::new(
            "/Applications/OnRustGram.app/Contents/MacOS/OnRustGram",
        ));
        assert!(plist.contains("<string>org.onrustgram.desktop</string>"));
        assert!(plist.contains("<string>/Applications/OnRustGram.app/Contents/MacOS/OnRustGram</string>"));
        assert!(plist.contains("<key>RunAtLoad</key>"));
    }
}
