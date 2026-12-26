#[cfg(target_os = "linux")]
use std::process::Command;

#[cfg(target_os = "linux")]
const NULL_SINK_NAME: &str = "sink_name=vadgate";
#[cfg(target_os = "linux")]
const REMAP_SOURCE_NAME: &str = "source_name=vadgate_mic";

#[cfg(target_os = "linux")]
#[derive(Debug, PartialEq, Eq)]
struct PulseModule {
    id: String,
    name: String,
    args: String,
}

#[cfg(target_os = "linux")]
fn parse_modules(output: &str) -> Vec<PulseModule> {
    output
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() {
                return None;
            }
            let mut fields = line.splitn(3, '\t');
            let id = fields.next()?.trim();
            let name = fields.next()?.trim();
            if id.is_empty() || name.is_empty() {
                return None;
            }
            let args = fields.next().unwrap_or("").trim();
            Some(PulseModule {
                id: id.to_string(),
                name: name.to_string(),
                args: args.to_string(),
            })
        })
        .collect()
}

#[cfg(target_os = "linux")]
fn arg_has_token(args: &str, token: &str) -> bool {
    args.split_whitespace().any(|part| part == token)
}

#[cfg(target_os = "linux")]
fn find_module_id(modules: &[PulseModule], name: &str, token: &str) -> Option<String> {
    modules
        .iter()
        .find(|m| m.name == name && arg_has_token(&m.args, token))
        .map(|m| m.id.clone())
}

#[cfg(target_os = "linux")]
fn pactl(args: &[&str]) -> Result<String, String> {
    let output = Command::new("pactl")
        .args(args)
        .output()
        .map_err(|e| format!("`pactl` could not be started: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if stderr.is_empty() {
            return Err(format!(
                "`pactl {}` failed with {}",
                args.join(" "),
                output.status
            ));
        }
        return Err(format!("`pactl {}` failed: {stderr}", args.join(" ")));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[cfg(target_os = "linux")]
fn load_module(args: &[&str]) -> Result<String, String> {
    let out = pactl(args)?;
    let id = out.trim().to_string();
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!("Unexpected `pactl load-module` output: {out:?}"));
    }
    Ok(id)
}

pub struct VirtualMicHandle {
    #[cfg(target_os = "linux")]
    module_ids: Vec<String>,
}

impl Drop for VirtualMicHandle {
    fn drop(&mut self) {
        #[cfg(target_os = "linux")]
        for id in &self.module_ids {
            if let Err(err) = pactl(&["unload-module", id]) {
                eprintln!("Virtual microphone module {id} could not be unloaded: {err}");
            }
        }
    }
}

/// Creates the Linux virtual microphone modules (`VADGate` sink and
/// `VAD-Gate Mikrofon` source) or adopts existing modules with the same names.
/// Returns `Ok(None)` on platforms without this feature.
#[cfg(target_os = "linux")]
pub fn ensure_loaded() -> Result<Option<VirtualMicHandle>, String> {
    let modules_output = pactl(&["list", "short", "modules"])?;
    let modules = parse_modules(&modules_output);
    let mut null_sink_id =
        find_module_id(&modules, "module-null-sink", NULL_SINK_NAME);
    let mut remap_source_id =
        find_module_id(&modules, "module-remap-source", REMAP_SOURCE_NAME);

    if remap_source_id.is_some() && null_sink_id.is_none() {
        // Stale remap source without its sink: remove it and recreate both.
        if let Some(id) = remap_source_id.take() {
            let _ = pactl(&["unload-module", &id]);
        }
    }

    let mut created_null_sink = false;
    if null_sink_id.is_none() {
        let id = load_module(&[
            "load-module",
            "module-null-sink",
            "sink_name=vadgate",
            "sink_properties=device.description=VADGate",
        ])?;
        null_sink_id = Some(id);
        created_null_sink = true;
    }

    if remap_source_id.is_none() {
        let result = load_module(&[
            "load-module",
            "module-remap-source",
            "master=vadgate.monitor",
            "source_name=vadgate_mic",
            r#"source_properties='device.description="VAD-Gate Mikrofon"'"#,
        ]);
        match result {
            Ok(id) => remap_source_id = Some(id),
            Err(err) => {
                if created_null_sink
                    && let Some(id) = null_sink_id
                {
                    let _ = pactl(&["unload-module", &id]);
                }
                return Err(err);
            }
        }
    }

    // Unload the remap source before its null sink.
    let module_ids = [remap_source_id, null_sink_id]
        .into_iter()
        .flatten()
        .collect();
    Ok(Some(VirtualMicHandle { module_ids }))
}

#[cfg(not(target_os = "linux"))]
pub fn ensure_loaded() -> Result<Option<VirtualMicHandle>, String> {
    Ok(None)
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "linux")]
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn parses_short_module_list() {
        let output = "536870912\tmodule-always-sink\t\t\n\
            536870913\tmodule-remap-source\tmaster=vadgate.monitor source_name=vadgate_mic source_properties='device.description=\"VAD-Gate Mikrofon\"'\n\
            536870914\tmodule-null-sink\tsink_name=vadgate sink_properties=device.description=VADGate\n";
        let modules = parse_modules(output);
        assert_eq!(modules.len(), 3);
        assert_eq!(modules[0].id, "536870912");
        assert_eq!(modules[0].name, "module-always-sink");
        assert_eq!(
            find_module_id(&modules, "module-null-sink", "sink_name=vadgate").as_deref(),
            Some("536870914")
        );
        assert_eq!(
            find_module_id(
                &modules,
                "module-remap-source",
                "source_name=vadgate_mic"
            )
            .as_deref(),
            Some("536870913")
        );
        assert!(find_module_id(&modules, "module-null-sink", "sink_name=other").is_none());
    }
}
