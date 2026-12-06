use crate::catalog::{Entry, Language, Part};
use glam::Vec2;
use wasm_bindgen::JsValue;
use web_sys::{
    AudioContext, GainNode, HtmlAudioElement, OscillatorNode, OscillatorType,
    SpeechSynthesisUtterance, StereoPannerNode, Window,
};

#[derive(Default)]
pub struct Feedback {
    pub sound: bool,
    pub vibration: bool,
    context: Option<AudioContext>,
    voice: Option<Tone>,
    sample: Option<HtmlAudioElement>,
    sample_pan: Option<StereoPannerNode>,
}

impl Feedback {
    pub fn toggle_sound(&mut self) -> Result<bool, JsValue> {
        if self.sound {
            self.sound = false;
            self.stop_audio();
            return Ok(false);
        }
        if self.context.is_none() {
            self.context = Some(AudioContext::new()?);
        }
        if let Some(context) = &self.context {
            let _ = context.resume()?;
        }
        self.sound = true;
        Ok(true)
    }

    pub fn touch(&mut self, window: &Window, entry: &Entry, index: usize, point: Vec2) {
        let part = &entry.parts[index];
        if self.vibration {
            let pulses = js_sys::Array::new();
            for duration in part.pattern() {
                pulses.push(&JsValue::from(*duration));
            }
            if Self::vibration_supported(window) {
                window.navigator().vibrate_with_pattern(&pulses);
            }
        }
        if !self.sound {
            return;
        }
        let Some(context) = &self.context else { return };
        let pan = (point.x * 2.0 - 1.0).clamp(-1.0, 1.0);
        let height = (1.0 - point.y).clamp(0.0, 1.0);
        let path = sample_path(entry, index);
        if self.voice.is_none() {
            self.voice = Tone::new(context).ok();
        }
        if let Some(voice) = &mut self.voice {
            let _ = voice.play(
                context,
                &part.kind,
                index,
                pan,
                height,
                if path.is_some() { 0.042 } else { 0.14 },
            );
        }
        if let Some(audio) = &self.sample {
            let _ = audio.pause();
        }
        if let Some(path) = path {
            if self.sample.is_none()
                && let Ok(audio) = HtmlAudioElement::new()
                && let (Ok(source), Ok(panner)) = (
                    context.create_media_element_source(&audio),
                    context.create_stereo_panner(),
                )
                && source.connect_with_audio_node(&panner).is_ok()
                && panner
                    .connect_with_audio_node(&context.destination())
                    .is_ok()
            {
                self.sample = Some(audio);
                self.sample_pan = Some(panner);
            }
            if let Some(audio) = &self.sample {
                if let Some(panner) = &self.sample_pan {
                    panner.pan().set_value(pan);
                }
                let source = format!("upstream/sounds/{path}.m4a");
                if audio.get_attribute("src").as_deref() == Some(&source) {
                    audio.set_current_time(0.0);
                } else {
                    audio.set_src(&source);
                }
                audio.set_volume(0.46);
                if let Ok(promise) = audio.play() {
                    wasm_bindgen_futures::spawn_local(async move {
                        let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
                    });
                }
            }
        }
    }

    pub fn speak(window: &Window, text: &str, language: Language) -> Result<(), JsValue> {
        if js_sys::Reflect::get(window, &JsValue::from_str("speechSynthesis"))?.is_undefined() {
            return Err("Speech synthesis is unavailable".into());
        }
        let speech = window.speech_synthesis()?;
        speech.cancel();
        let utterance = SpeechSynthesisUtterance::new_with_text(text)?;
        utterance.set_lang(language.pick("en-IN", "hi-IN"));
        utterance.set_rate(0.92);
        speech.speak(&utterance);
        Ok(())
    }

    pub fn vibration_supported(window: &Window) -> bool {
        js_sys::Reflect::get(&window.navigator(), &JsValue::from_str("vibrate"))
            .is_ok_and(|method| method.is_function())
    }

    pub fn stop_vibration(window: &Window) {
        if Self::vibration_supported(window) {
            window.navigator().vibrate_with_duration(0);
        }
    }

    pub fn stop(&mut self, window: &Window) {
        if js_sys::Reflect::has(window, &JsValue::from_str("speechSynthesis")).unwrap_or(false)
            && let Ok(speech) = window.speech_synthesis()
        {
            speech.cancel();
        }
        self.clear_contact(window);
    }

    pub fn clear_contact(&mut self, window: &Window) {
        self.stop_audio();
        if self.vibration {
            Self::stop_vibration(window);
        }
    }
    fn stop_audio(&mut self) {
        if let Some(voice) = &mut self.voice {
            voice.stop();
        }
        if let Some(sample) = &self.sample {
            let _ = sample.pause();
        }
    }
}

struct Tone {
    gain: GainNode,
    panner: StereoPannerNode,
    oscillator: Option<OscillatorNode>,
}

impl Tone {
    fn new(context: &AudioContext) -> Result<Self, JsValue> {
        let gain = context.create_gain()?;
        let panner = context.create_stereo_panner()?;
        gain.connect_with_audio_node(&panner)?;
        panner.connect_with_audio_node(&context.destination())?;
        Ok(Self {
            gain,
            panner,
            oscillator: None,
        })
    }

    fn stop(&mut self) {
        if let Some(oscillator) = self.oscillator.take() {
            let _ = oscillator.stop_with_when(0.0);
            let _ = oscillator.disconnect();
        }
    }

    fn play(
        &mut self,
        context: &AudioContext,
        kind: &str,
        index: usize,
        pan: f32,
        height: f32,
        amplitude: f32,
    ) -> Result<(), JsValue> {
        self.stop();
        let oscillator = context.create_oscillator()?;
        let semitone = [0.0_f32, 3.0, 5.0, 7.0, 10.0, 12.0, 15.0, 17.0][index % 8];
        oscillator
            .frequency()
            .set_value(220.0 * 2.0_f32.powf(semitone / 12.0 + 0.72 * height - 0.36));
        oscillator.set_type(match kind {
            "wall" | "boundary" => OscillatorType::Triangle,
            "folds" | "branch" => OscillatorType::Square,
            _ => OscillatorType::Sine,
        });
        let time = context.current_time();
        let gain = self.gain.gain();
        gain.cancel_scheduled_values(time)?;
        gain.set_value_at_time(0.001, time)?;
        gain.exponential_ramp_to_value_at_time(amplitude, time + 0.018)?;
        gain.exponential_ramp_to_value_at_time(0.001, time + 0.24)?;
        self.panner.pan().set_value(pan);
        oscillator.connect_with_audio_node(&self.gain)?;
        oscillator.start_with_when(time)?;
        oscillator.stop_with_when(time + 0.25)?;
        self.oscillator = Some(oscillator);
        Ok(())
    }
}

fn sample_path(entry: &Entry, index: usize) -> Option<String> {
    let Some(kind) = entry.id.strip_prefix("v-instruments-") else {
        let species = entry.id.rsplit('-').next()?;
        let path = match species {
            "cow" => "fx/cow",
            "horse" => "fx/horse",
            "pig" => "fx/pig",
            "sheep" => "fx/sheep",
            "deer" => "fx/deer",
            "wolf" => "fx/wolf",
            "bear" => "fx/bear",
            "dog" => "fx/dog",
            "cat" => "fx/cat",
            "elephant" => "fx/elephant",
            "hippo" => "fx/hippo",
            "lion" => "fx/lion",
            "whale" => "fx/humpback",
            "dolphin" => "fx/dolphin",
            "v8" => "loop/v8",
            _ if entry.group == "sealife" => "loop/bubbles",
            _ if entry.group == "windmills-and-watermills" && entry.id.contains("wheel") => {
                "loop/watermill"
            }
            _ if entry.group == "windmills-and-watermills" => "loop/wind_turbine",
            _ if entry.id.ends_with("steam-engine") => "loop/steam_engine",
            _ if entry.id.ends_with("industrial-electric-motor") => "loop/hum",
            _ if entry.id.ends_with("stirling-engine") || entry.id == "bicycle-hub" => "loop/gears",
            _ if entry.id == "window-air-conditioner" => "loop/compressor",
            _ if entry.id == "electromagnet" => "loop/hum",
            _ if matches!(entry.group.as_str(), "trees" | "jungle") => "loop/wind_tree",
            _ => return None,
        };
        return Some(path.into());
    };
    let (folder, notes): (&str, &[u8]) = match kind {
        "acoustic-guitar" | "electric-guitar" => ("guitar", &[46, 52, 56, 60, 64, 68, 72]),
        "bass-guitar" => ("bass_pizz", &[28, 34, 42, 49, 56, 59]),
        "cello" => ("cello_arco", &[36, 43, 53, 60, 67, 74]),
        "grand-piano" | "keyboard" => ("piano", &[50, 54, 58, 62, 66, 70, 74]),
        "saxophone" => ("sax", &[44, 52, 56, 64, 68, 76, 84]),
        "trumpet" => ("trumpet", &[53, 60, 63, 67, 74, 81]),
        "ukulele" => ("ukulele", &[60, 62, 64, 65, 67, 69, 71, 72]),
        "violin" => ("violin_arco", &[55, 60, 64, 67, 72, 76, 79]),
        "xylophone" => ("xylophone", &[55, 60, 67, 72, 79, 84, 91, 96]),
        "drum-kit" => {
            return Some(format!(
                "drums/{}",
                ["kick", "snare", "tom_hi", "hat", "cymbal"][index % 5]
            ));
        }
        _ => return None,
    };
    Some(format!("{folder}/{}", notes[index % notes.len()]))
}

pub fn active_actuators(part: &Part, index: usize) -> [bool; 6] {
    let mut lights = [false; 6];
    lights[index % 5] = true;
    if part.pattern().len() > 1 {
        lights[(index + 1) % 5] = true;
    }
    lights[5] = matches!(part.kind.as_str(), "wall" | "core" | "big");
    lights
}
