//! What the mixer reads: the audio module's payload (`modules/audio/src/mixer.rs`
//! `payload`) and its meters' live values (`levels`). Every field is lenient
//! like QML's `?? default`: a `null` icon or output reads as `None`.

use std::collections::HashMap;

use serde::Deserialize;

/// An output or an input.
#[derive(Debug, Default, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Device {
    pub name: String,
    pub description: Option<String>,
    pub volume: f64,
    pub muted: bool,
    pub icon: Option<String>,
    pub default: bool,
}

/// One stream of an app playing or recording.
#[derive(Debug, Default, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Stream {
    pub id: String,
    pub target: Option<String>,
    pub title: Option<String>,
    pub volume: f64,
    pub muted: bool,
    pub playing: Option<bool>,
    pub recording: Option<bool>,
    pub output: Option<String>,
}

/// An app playing or recording, with its streams.
#[derive(Debug, Default, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct App {
    pub id: String,
    pub target: Option<String>,
    pub name: Option<String>,
    pub title: Option<String>,
    pub icon: Option<String>,
    pub volume: f64,
    pub muted: bool,
    pub playing: Option<bool>,
    pub recording: Option<bool>,
    pub output: Option<String>,
    pub streams: Vec<Stream>,
}

/// The mixer's payload, and the control center card's.
#[derive(Debug, Default, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Mixer {
    pub connected: bool,
    pub max_volume: Option<f64>,
    pub output: Option<Device>,
    pub input: Option<Device>,
    pub outputs: Vec<Device>,
    pub inputs: Vec<Device>,
    pub apps: Vec<App>,
    pub recorders: Vec<App>,
}

impl Mixer {
    /// `payload?.max_volume ?? 100`.
    pub fn max_volume(&self) -> f64 {
        match self.max_volume {
            Some(max) if max > 0. => max,
            _ => 100.,
        }
    }
}

/// The recording apps' and streams' meters.
#[derive(Debug, Default, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Recording {
    pub streams: HashMap<String, f32>,
    pub apps: HashMap<String, f32>,
}

/// The meters' levels, from the module's live values.
#[derive(Debug, Default, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Levels {
    pub output: f32,
    pub input: f32,
    pub streams: HashMap<String, f32>,
    pub apps: HashMap<String, f32>,
    pub recording: Recording,
}

#[cfg(test)]
mod tests {
    use mochi_ui_kit::payload;
    use serde_json::json;

    use super::*;

    /// The "apps" tour step's payload in `modules/audio/src/tour.rs`.
    #[test]
    fn the_tour_payload_parses() {
        let value = json!({
            "connected": true,
            "max_volume": 150,
            "output": {"name": "out", "description": "Arctis Nova 7", "volume": 62,
                       "muted": false, "icon": "headset", "default": true},
            "input": {"name": "in", "description": "Webcam microphone", "volume": 80,
                      "muted": false, "icon": "microphone", "default": true},
            "outputs": [
                {"name": "out", "description": "Arctis Nova 7", "volume": 62, "muted": false,
                 "icon": "headset", "default": true},
                {"name": "speakers", "description": "Speakers", "volume": 40, "muted": false,
                 "icon": "speaker", "default": false}
            ],
            "inputs": [
                {"name": "in", "description": "Webcam microphone", "volume": 80, "muted": false,
                 "icon": "microphone", "default": true}
            ],
            "apps": [
                {"id": "spotify", "name": "Spotify", "title": "Teardrop", "icon": "spotify",
                 "volume": 70, "muted": false, "playing": true, "output": "out",
                 "streams": [{"id": "42", "title": "Teardrop", "volume": 70, "muted": false,
                              "playing": true, "output": "out"}]},
                {"id": "firefox", "name": "Firefox", "title": "A video", "icon": "firefox",
                 "volume": 100, "muted": true, "playing": false, "output": "out", "streams": []}
            ]
        });
        let mixer: Mixer = payload(&value);
        assert!(mixer.connected);
        assert_eq!(mixer.max_volume(), 150.);
        assert_eq!(mixer.outputs.len(), 2);
        assert_eq!(mixer.output.as_ref().map(|d| d.volume), Some(62.));
        assert_eq!(mixer.apps[0].streams[0].id, "42");
        assert_eq!(mixer.apps[1].playing, Some(false));
        assert!(mixer.recorders.is_empty());
    }

    /// The "recording" tour step's recorders, and what the backend sends
    /// for an app without an icon or an output.
    #[test]
    fn recorders_and_nulls_parse() {
        let value = json!({
            "connected": true,
            "max_volume": 100,
            "output": null,
            "input": null,
            "apps": [{"id": "mpv", "target": "mpv", "name": "mpv", "title": "", "icon": null,
                      "volume": 50, "muted": false, "playing": true, "output": null,
                      "streams": [{"id": "7", "target": "7", "title": "a.mkv", "volume": 50,
                                   "muted": false, "playing": true, "output": null}]}],
            "recorders": [
                {"id": "Discord", "target": "recording:Discord", "name": "Discord", "title": "",
                 "icon": "discord", "volume": 100, "muted": false, "recording": true, "streams": []},
                {"id": "OBS", "target": "recording:OBS", "name": "OBS", "title": "",
                 "icon": "com.obsproject.Studio", "volume": 70, "muted": true,
                 "recording": false, "streams": []}
            ]
        });
        let mixer: Mixer = payload(&value);
        assert_eq!(mixer.output, None);
        assert_eq!(mixer.apps[0].icon, None);
        assert_eq!(mixer.apps[0].streams[0].output, None);
        assert_eq!(mixer.recorders[1].target.as_deref(), Some("recording:OBS"));
        assert_eq!(mixer.recorders[1].recording, Some(false));
    }

    #[test]
    fn a_disconnected_mixer_parses() {
        let mixer: Mixer = payload(&json!({"connected": false}));
        assert!(!mixer.connected);
        assert_eq!(mixer.max_volume(), 100.);
    }

    /// What `mixer::levels` sends.
    #[test]
    fn levels_parse() {
        let levels: Levels = payload(&json!({
            "output": 0.5, "input": 0.25,
            "streams": {"42": 0.4}, "apps": {"spotify": 0.4},
            "recording": {"streams": {"9": 0.1}, "apps": {"Discord": 0.1}}
        }));
        assert_eq!(levels.output, 0.5);
        assert_eq!(levels.apps.get("spotify"), Some(&0.4));
        assert_eq!(levels.recording.apps.get("Discord"), Some(&0.1));
    }
}
