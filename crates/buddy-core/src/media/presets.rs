//! The quality choices of the Media dialog, as yt-dlp format selectors.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Preset {
    #[default]
    Best,
    P1080,
    P720,
    P480,
    AudioMp3,
    AudioM4a,
}

impl Preset {
    pub fn selector(self) -> &'static str {
        match self {
            Preset::Best => "bv*+ba/b",
            Preset::P1080 => "bv*[height<=1080]+ba/b[height<=1080]/b",
            Preset::P720 => "bv*[height<=720]+ba/b[height<=720]/b",
            Preset::P480 => "bv*[height<=480]+ba/b[height<=480]/b",
            Preset::AudioMp3 | Preset::AudioM4a => "ba/b",
        }
    }

    /// For a live stream: HLS first because that is what FFmpeg can record. One format with both
    /// picture and sound if there is one, else FFmpeg records the two tracks into one file.
    pub fn live_selector(self) -> String {
        let h = match self {
            Preset::AudioMp3 | Preset::AudioM4a => {
                return "ba[protocol^=m3u8]/b[protocol^=m3u8]/ba/b".into()
            }
            Preset::Best => String::new(),
            Preset::P1080 => "[height<=1080]".into(),
            Preset::P720 => "[height<=720]".into(),
            Preset::P480 => "[height<=480]".into(),
        };
        format!(
            "b{h}[protocol^=m3u8]/bv*{h}[protocol^=m3u8]+ba[protocol^=m3u8]/b{h}/bv*{h}+ba/b/bv*+ba"
        )
    }

    pub fn audio_format(self) -> Option<&'static str> {
        match self {
            Preset::AudioMp3 => Some("mp3"),
            Preset::AudioM4a => Some("m4a"),
            _ => None,
        }
    }

    /// Extension of the finished file.
    pub fn ext(self, container: &str) -> String {
        self.audio_format().unwrap_or(container).to_string()
    }

    /// The preset for "at most this tall".
    pub fn for_height(h: Option<u32>) -> Preset {
        match h {
            None => Preset::Best,
            Some(h) if h >= 1080 => Preset::P1080,
            Some(h) if h >= 720 => Preset::P720,
            _ => Preset::P480,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selectors() {
        assert_eq!(Preset::Best.selector(), "bv*+ba/b");
        assert_eq!(Preset::AudioMp3.audio_format(), Some("mp3"));
        assert_eq!(Preset::P720.ext("mp4"), "mp4");
        assert_eq!(Preset::AudioM4a.ext("mp4"), "m4a");
        assert_eq!(Preset::for_height(Some(720)), Preset::P720);
        // Some live streams have no format with both picture and sound.
        assert!(Preset::Best
            .live_selector()
            .contains("/bv*[protocol^=m3u8]+ba"));
    }
}
