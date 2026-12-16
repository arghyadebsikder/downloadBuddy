//! The quality choices of the Media dialog, as yt-dlp format selectors.
use serde::{Deserialize, Serialize};

/// The picture heights people choose from, tallest first. YouTube and most video sites offer
/// exactly these steps (a wide film at 1920x804 is still "1080p").
pub const LADDER: [u32; 9] = [4320, 2160, 1440, 1080, 720, 480, 360, 240, 144];

/// Stereo sound if there is any: a 5.1 track triples the size and many players mix it badly.
/// `?` keeps formats that don't say how many channels they have.
const STEREO: &str = "ba[audio_channels<=?2]";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Preset {
    #[default]
    Best,
    P4320,
    P2160,
    P1440,
    P1080,
    P720,
    P480,
    P360,
    P240,
    P144,
    AudioMp3,
    AudioM4a,
}

impl Preset {
    /// The tallest picture this preset allows (None for "best" and the audio presets).
    pub fn height(self) -> Option<u32> {
        match self {
            Preset::P4320 => Some(4320),
            Preset::P2160 => Some(2160),
            Preset::P1440 => Some(1440),
            Preset::P1080 => Some(1080),
            Preset::P720 => Some(720),
            Preset::P480 => Some(480),
            Preset::P360 => Some(360),
            Preset::P240 => Some(240),
            Preset::P144 => Some(144),
            Preset::Best | Preset::AudioMp3 | Preset::AudioM4a => None,
        }
    }

    pub fn is_audio(self) -> bool {
        matches!(self, Preset::AudioMp3 | Preset::AudioM4a)
    }

    /// The preset for a step of the ladder (4320, 2160 ... 144).
    pub fn from_step(step: u32) -> Option<Preset> {
        Some(match step {
            4320 => Preset::P4320,
            2160 => Preset::P2160,
            1440 => Preset::P1440,
            1080 => Preset::P1080,
            720 => Preset::P720,
            480 => Preset::P480,
            360 => Preset::P360,
            240 => Preset::P240,
            144 => Preset::P144,
            _ => return None,
        })
    }

    /// The smallest step that fits a picture this tall: 804 and 1080 are "1080p", 1081 is "1440p".
    pub fn step_for(height: u32) -> u32 {
        LADDER
            .iter()
            .rev()
            .copied()
            .find(|s| *s >= height)
            .unwrap_or(LADDER[0])
    }

    /// The preset for "at most this tall".
    pub fn for_height(h: Option<u32>) -> Preset {
        match h {
            None => Preset::Best,
            Some(h) => Preset::from_step(Preset::step_for(h)).unwrap_or(Preset::Best),
        }
    }

    pub fn selector(self) -> String {
        match self {
            Preset::AudioMp3 => format!("{STEREO}/ba/b"),
            // YouTube's own AAC track is already M4A: taking it avoids a second, lossy encode.
            Preset::AudioM4a => {
                format!("ba[ext=m4a][audio_channels<=?2]/ba[ext=m4a]/{STEREO}/ba/b")
            }
            // Every video preset allows every format; `sort` is what picks the resolution.
            _ => format!("bv*+{STEREO}/bv*+ba/b"),
        }
    }

    /// How the allowed formats are ranked. `res` is the shorter side of the picture, so a vertical
    /// 1080x1920 video is "1080p" like a wide one. `res:720` takes the largest up to 720, or the
    /// smallest above it when there is nothing that small. Then H.264 and AAC, which every player,
    /// phone and TV can play (AV1 and Opus in an MP4 often can't be). Only for downloads that have
    /// a picture.
    pub fn sort(self) -> Option<String> {
        if self.is_audio() {
            return None;
        }
        let res = match self.height() {
            Some(h) => format!("res:{h}"),
            None => "res".into(),
        };
        Some(format!("{res},vcodec:h264,acodec:aac"))
    }

    /// For a live stream: HLS first because that is what FFmpeg can record. One format with both
    /// picture and sound if there is one, else FFmpeg records the two tracks into one file.
    pub fn live_selector(self) -> String {
        if self.is_audio() {
            return "ba[protocol^=m3u8]/b[protocol^=m3u8]/ba/b".into();
        }
        "b[protocol^=m3u8]/bv*[protocol^=m3u8]+ba[protocol^=m3u8]/b/bv*+ba".into()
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selectors() {
        assert_eq!(
            Preset::Best.selector(),
            "bv*+ba[audio_channels<=?2]/bv*+ba/b"
        );
        assert_eq!(Preset::Best.sort().unwrap(), "res,vcodec:h264,acodec:aac");
        assert_eq!(Preset::AudioMp3.audio_format(), Some("mp3"));
        assert_eq!(Preset::P720.ext("mp4"), "mp4");
        assert_eq!(Preset::AudioM4a.ext("mp4"), "m4a");
        assert_eq!(Preset::for_height(Some(720)), Preset::P720);
        // Some live streams have no format with both picture and sound.
        assert!(Preset::Best
            .live_selector()
            .contains("/bv*[protocol^=m3u8]+ba"));
    }

    #[test]
    fn every_step_has_a_preset_that_ranks_by_its_height() {
        for step in LADDER {
            let p = Preset::from_step(step).unwrap();
            assert_eq!(p.height(), Some(step));
            assert_eq!(
                p.sort().unwrap(),
                format!("res:{step},vcodec:h264,acodec:aac")
            );
            // A height filter would treat a vertical 1080x1920 video as 1920p.
            assert!(!p.selector().contains("height"));
            assert!(!p.live_selector().contains("height"));
            assert!(!p.is_audio());
        }
        assert_eq!(Preset::from_step(1000), None);
    }

    #[test]
    fn heights_round_up_to_the_step_people_know() {
        assert_eq!(Preset::step_for(804), 1080); // a wide film in "1080p"
        assert_eq!(Preset::step_for(1080), 1080);
        assert_eq!(Preset::step_for(1081), 1440);
        assert_eq!(Preset::step_for(2160), 2160);
        assert_eq!(Preset::step_for(90), 144);
        assert_eq!(Preset::step_for(9000), 4320);
        assert_eq!(Preset::for_height(Some(2000)), Preset::P2160);
    }

    #[test]
    fn audio_presets_keep_stereo_and_take_the_native_aac_track() {
        let m4a = Preset::AudioM4a.selector();
        assert!(m4a.starts_with("ba[ext=m4a][audio_channels<=?2]/"));
        assert!(Preset::AudioMp3
            .selector()
            .starts_with("ba[audio_channels<=?2]/"));
        assert_eq!(Preset::AudioMp3.sort(), None);
        assert_eq!(Preset::AudioM4a.sort(), None);
        assert!(Preset::AudioMp3.is_audio() && Preset::AudioM4a.is_audio());
        assert!(!Preset::Best.is_audio());
    }

    #[test]
    fn names_on_the_wire_are_stable() {
        // Saved settings and the Android app store these words.
        for (p, w) in [
            (Preset::Best, "best"),
            (Preset::P2160, "p2160"),
            (Preset::P1080, "p1080"),
            (Preset::P144, "p144"),
            (Preset::AudioMp3, "audioMp3"),
            (Preset::AudioM4a, "audioM4a"),
        ] {
            assert_eq!(serde_json::to_string(&p).unwrap(), format!("\"{w}\""));
            assert_eq!(
                serde_json::from_str::<Preset>(&format!("\"{w}\"")).unwrap(),
                p
            );
        }
    }
}
