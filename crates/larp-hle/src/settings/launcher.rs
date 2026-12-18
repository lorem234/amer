//! Normal Loren Play passes startup choices, while command-line overrides
//! and the fixed presets retain their original precedence. Send only actual
//! F10 edits back to the launcher, including when it closes during play.
use super::{Opt, save};
use std::path::PathBuf;
use std::sync::OnceLock;

pub(super) fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| matches!(std::env::var("LARP_LAUNCHER_F10").as_deref(), Ok("1" | "managed")))
}

pub(super) fn seed(opts: &mut [Opt]) {
    for opt in opts {
        let Some((_, number)) = &opt.env else { continue };
        if choice(opt.def.key, "default").is_none() {
            continue;
        }
        // The launcher rounds one and two thirds to three decimals.
        let epsilon = if opt.def.key == "upscaler_mode" { 0.0005 } else { 1e-6 };
        if let Some(i) = opt.def.choices.iter().position(|c| (c.value - number).abs() < epsilon) {
            opt.wanted = Some(i);
            opt.env = None;
        }
    }
}

fn choice<'a>(key: &str, value: &'a str) -> Option<(&'static str, &'a str)> {
    let default = value == "default";
    Some(match key {
        "resolution" => ("resolution", if default { "Auto" } else { value }),
        "frame_rate" => ("fps_cap", if default { "30" } else { value }),
        "upscaler" => ("upscaler", if default { "off" } else { value }),
        "upscaler_mode" => ("upscaler_scale", match value {
            "native" => "1.00",
            "ultra quality" => "0.77",
            "quality" => "0.667",
            "balanced" => "0.58",
            "0.5333" => "0.5333",
            "performance" | "default" => "0.50",
            "ultra performance" => "0.333",
            _ => return None,
        }),
        "upscaler_sharpening" => ("sharpening", match value {
            "default" => "off", "1" => "1.0", _ => value,
        }),
        "frame_generation" => ("frame_gen", if default { "off" } else { value }),
        "frame_generator" => ("frame_generator", if default { "Auto" } else { value }),
        "reflex" => ("reflex", if default { "Auto" } else { value }),
        "console" => ("console", if default { "series-s" } else { value }),
        "prompts" => ("prompts", if default { "auto" } else { value }),
        "display_mode" => ("display_mode", if default { "windowed" } else { value }),
        "stream_budget" => ("stream_budget", if default { "Auto" } else { value }),
        _ => return None,
    })
}

pub(super) fn record(key: &str, value: &str) {
    if !enabled() { return; }
    let Some((key, value)) = choice(key, value) else { return };
    let Some(data) = std::env::var_os("LARP_DATA_DIR") else { return };
    let path = PathBuf::from(data).join("loren-f10.ini");
    let old = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => {
            tracing::warn!("settings: could not read launcher edits: {e}");
            return;
        }
    };
    let mut edits = String::new();
    for line in old.lines() {
        if let Some((k, _)) = line.split_once('=') && k.trim() != key {
            edits.push_str(line);
            edits.push('\n');
        }
    }
    edits.push_str(&format!("{key} = {value}\n"));
    if let Err(e) = save(&path, &edits) {
        tracing::warn!("settings: could not save launcher edits: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_f10_preserves_graphics_selections_as_editable_choices() {
        for (key, number, name, result) in [
            ("upscaler", 1.0, "upscaler", "dlss"),
            ("upscaler_mode", 0.667, "upscaler_scale", "0.667"),
            ("upscaler_mode", 0.5333, "upscaler_scale", "0.5333"),
            ("frame_generation", 1.0, "frame_gen", "2x"),
            ("frame_generator", 1.0, "frame_generator", "dlss"),
            ("frame_rate", 240.0, "fps_cap", "240"),
            ("upscaler_sharpening", 1.0, "sharpening", "1.0"),
        ] {
            let def = super::super::SETTINGS.iter().find(|s| s.key == key).unwrap();
            let mut opt = Opt { def, wanted: None, running: None, queued: None, title: None, env: Some((String::new(), number)) };
            seed(std::slice::from_mut(&mut opt));
            assert!(opt.env.is_none());
            assert_eq!(choice(key, def.choices[opt.wanted.unwrap()].text), Some((name, result)));
        }
        assert_eq!(choice("prompts", "default"), Some(("prompts", "auto")));
        assert_eq!(choice("trainer", "1"), None);
    }
}
