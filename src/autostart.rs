use std::fs;
use std::path::PathBuf;

pub fn autostart_command() -> String {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("silero-audio-gate"));
    format!("\"{}\" --autostart", exe.display())
}

#[cfg(windows)]
fn reg_command() -> std::process::Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut cmd = std::process::Command::new("reg");
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

#[cfg(windows)]
pub fn is_autostart_enabled() -> bool {
    reg_command()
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
    let output = if enabled {
        reg_command()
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
        reg_command()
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
