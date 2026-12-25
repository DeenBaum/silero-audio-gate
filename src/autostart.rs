use std::fs;
use std::path::PathBuf;

pub fn autostart_command() -> String {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("silero-audio-gate"));
    format!("\"{}\" --autostart", exe.display())
}

#[cfg(windows)]
pub fn is_autostart_enabled() -> bool {
    use std::process::Command;
    Command::new("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
            "/v",
            "SileroVADAudioGate",
        ])
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false)
}

#[cfg(windows)]
pub fn set_autostart_enabled(enabled: bool) -> Result<(), String> {
    use std::process::Command;
    let output = if enabled {
        Command::new("reg")
            .args([
                "add",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "SileroVADAudioGate",
                "/t",
                "REG_SZ",
                "/d",
                &autostart_command(),
                "/f",
            ])
            .output()
    } else {
        Command::new("reg")
            .args([
                "delete",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "SileroVADAudioGate",
                "/f",
            ])
            .output()
    }
    .map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

#[cfg(not(windows))]
fn linux_autostart_file() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home)
        .join(".config")
        .join("autostart")
        .join("silero-vad-audio-gate.desktop")
}

#[cfg(not(windows))]
pub fn is_autostart_enabled() -> bool {
    linux_autostart_file().is_file()
}

#[cfg(not(windows))]
pub fn set_autostart_enabled(enabled: bool) -> Result<(), String> {
    let path = linux_autostart_file();
    if enabled {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let content = format!(
            "[Desktop Entry]\nType=Application\nName=Silero VAD Audio-Gate\n\
             Comment=Audio gate with Silero VAD\nExec={}\nTerminal=false\n\
             X-GNOME-Autostart-enabled=true\n",
            autostart_command()
        );
        fs::write(path, content).map_err(|e| e.to_string())
    } else {
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}
