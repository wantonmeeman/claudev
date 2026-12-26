//! Speech to text with NVIDIA Parakeet, run by ONNX Runtime on this computer.
//!
//! The model is a "transducer": the encoder turns audio into frames, then a small decoder walks
//! along them, each step either writing a token or moving on. It also says how far to move (TDT).
//! This follows the onnx-asr library the Python version used, so the same files give the same words.
use ort::environment::Environment;
use ort::session::{Session, builder::GraphOptimizationLevel};
use ort::value::Tensor;
use std::path::Path;

const SAMPLE_RATE: usize = 16_000;
/// Longer recordings are split at pauses first.
const LONG_AUDIO: usize = 25 * SAMPLE_RATE;
const MAX_TOKENS_PER_FRAME: usize = 10;
const STATE: usize = 640;
const PREPROCESSOR: &[u8] = include_bytes!("../models/nemo128.onnx");

pub type Result<T> = std::result::Result<T, String>;

fn text<E: std::fmt::Display>(error: E) -> String {
    error.to_string()
}

fn session(environment: &Environment) -> Result<ort::session::builder::SessionBuilder> {
    // 4 threads measured fastest; idle ones sleep instead of busy-waiting
    Session::builder(environment).map_err(text)?
        .with_optimization_level(GraphOptimizationLevel::All).map_err(text)?
        .with_intra_threads(4).map_err(text)?
        .with_intra_op_spinning(false).map_err(text)
}

pub struct Recognizer {
    environment: Environment,
    preprocessor: Session,
    encoder: Session,
    decoder: Session,
    vocab: Vec<String>,
    voice_detector: std::path::PathBuf,
}

impl Recognizer {
    /// `runtime` is the ONNX Runtime library; `model` holds the Parakeet files.
    pub fn load(runtime: &Path, model: &Path, voice_detector: &Path) -> Result<Self> {
        let environment = ort::init_from(runtime).map_err(text)?.build().map_err(text)?;
        let vocab = std::fs::read_to_string(model.join("vocab.txt")).map_err(text)?;
        let vocab = vocab.lines()
            .map(|line| line.rsplit_once(' ').map(|(token, _)| token.replace('\u{2581}', " ")))
            .collect::<Option<Vec<_>>>().ok_or("vocab.txt is damaged")?;
        let mut recognizer = Self {
            preprocessor: session(&environment)?.commit_from_memory(PREPROCESSOR).map_err(text)?,
            encoder: session(&environment)?.commit_from_file(model.join("encoder-model.int8.onnx")).map_err(text)?,
            decoder: session(&environment)?.commit_from_file(model.join("decoder_joint-model.int8.onnx")).map_err(text)?,
            vocab,
            environment,
            voice_detector: voice_detector.to_path_buf(),
        };
        recognizer.phrase(&vec![0.0; SAMPLE_RATE])?; // warm up
        Ok(recognizer)
    }

    /// Words in 16 kHz mono audio, samples between -1 and 1.
    pub fn recognize(&mut self, audio: &[f32]) -> Result<String> {
        if audio.len() <= LONG_AUDIO {
            return self.phrase(audio);
        }
        let mut pieces = Vec::new();
        for (start, end) in self.pieces(audio)? {
            pieces.push(self.phrase(&audio[start..end])?);
        }
        Ok(pieces.join(" "))
    }

    /// The stretches of speech a long recording is cut into: (start, end) in samples.
    pub fn pieces(&mut self, audio: &[f32]) -> Result<Vec<(usize, usize)>> {
        Ok(segments(&self.speech_probabilities(audio)?, audio.len()))
    }

    fn phrase(&mut self, audio: &[f32]) -> Result<String> {
        let length = Tensor::from_array(([1usize], vec![audio.len() as i64])).map_err(text)?;
        let waveform = Tensor::from_array(([1, audio.len()], audio.to_vec())).map_err(text)?;
        let features = self.preprocessor
            .run(ort::inputs!["waveforms" => waveform, "waveforms_lens" => length]).map_err(text)?;
        let encoded = self.encoder
            .run(ort::inputs!["audio_signal" => &features["features"], "length" => &features["features_lens"]])
            .map_err(text)?;
        let (shape, frames) = encoded["outputs"].try_extract_tensor::<f32>().map_err(text)?; // [1, width, time]
        let (width, time) = (shape[1] as usize, shape[2] as usize);
        let used = encoded["encoded_lengths"].try_extract_tensor::<i64>().map_err(text)?.1[0] as usize;

        let blank = self.vocab.len() - 1; // "<blk>" is last
        let mut state = [vec![0.0f32; 2 * STATE], vec![0.0f32; 2 * STATE]];
        let (mut words, mut last, mut t, mut emitted) = (String::new(), blank as i32, 0, 0);
        while t < used.min(time) {
            let frame: Vec<f32> = (0..width).map(|d| frames[d * time + t]).collect();
            let out = self.decoder.run(ort::inputs![
                "encoder_outputs" => Tensor::from_array(([1, width, 1], frame)).map_err(text)?,
                "targets" => Tensor::from_array(([1usize, 1], vec![last])).map_err(text)?,
                "target_length" => Tensor::from_array(([1usize], vec![1i32])).map_err(text)?,
                "input_states_1" => Tensor::from_array(([2, 1, STATE], state[0].clone())).map_err(text)?,
                "input_states_2" => Tensor::from_array(([2, 1, STATE], state[1].clone())).map_err(text)?,
            ]).map_err(text)?;
            let scores = out["outputs"].try_extract_tensor::<f32>().map_err(text)?.1;
            let (tokens, steps) = scores.split_at(self.vocab.len()); // token scores, then how far to move
            let (token, step) = (argmax(tokens), argmax(steps));
            if token != blank {
                state[0] = out["output_states_1"].try_extract_tensor::<f32>().map_err(text)?.1.to_vec();
                state[1] = out["output_states_2"].try_extract_tensor::<f32>().map_err(text)?.1.to_vec();
                words += &self.vocab[token];
                last = token as i32;
                emitted += 1;
            }
            if step > 0 {
                t += step;
                emitted = 0;
            } else if token == blank || emitted == MAX_TOKENS_PER_FRAME {
                t += 1;
                emitted = 0;
            }
        }
        Ok(words.trim_start_matches(' ').to_string())
    }

    /// How likely each 32 ms of audio is speech (Silero).
    fn speech_probabilities(&mut self, audio: &[f32]) -> Result<Vec<f32>> {
        let mut detector = session(&self.environment)?.commit_from_file(&self.voice_detector).map_err(text)?;
        let mut state = vec![0.0f32; 2 * 128];
        let mut context = vec![0.0f32; CONTEXT];
        let mut probabilities = Vec::new();
        for chunk in audio.chunks(HOP) {
            let mut frame = context.clone();
            frame.extend_from_slice(chunk);
            frame.resize(CONTEXT + HOP, 0.0);
            context = frame[HOP..].to_vec();
            let out = detector.run(ort::inputs![
                "input" => Tensor::from_array(([1, CONTEXT + HOP], frame)).map_err(text)?,
                "state" => Tensor::from_array(([2usize, 1, 128], state.clone())).map_err(text)?,
                "sr" => Tensor::from_array(([1usize], vec![SAMPLE_RATE as i64])).map_err(text)?,
            ]).map_err(text)?;
            probabilities.push(out["output"].try_extract_tensor::<f32>().map_err(text)?.1[0]);
            state = out["stateN"].try_extract_tensor::<f32>().map_err(text)?.1.to_vec();
        }
        Ok(probabilities)
    }
}

fn argmax(values: &[f32]) -> usize {
    (1..values.len()).fold(0, |best, i| if values[i] > values[best] { i } else { best })
}

const HOP: usize = 512;
const CONTEXT: usize = 64;

/// Cut a long recording at pauses into pieces of speech of at most 20 s: (start, end) in samples.
fn segments(probabilities: &[f32], length: usize) -> Vec<(usize, usize)> {
    let mut cutter = Cutter::default();
    for (frame, &probability) in probabilities.iter().enumerate() {
        cutter.process(probability, (frame * HOP) as i64);
    }
    cutter.finish(length as i64);
    cutter.done.iter().map(|&(start, end)| (start as usize, (end as usize).min(length))).collect()
}

const THRESHOLD: f32 = 0.5;
const SILENCE_THRESHOLD: f32 = 0.35;
const PAD: i64 = 480; // 30 ms
const MIN_SPEECH: i64 = 4000; // 250 ms
const MIN_SILENCE: i64 = 1600; // 100 ms
const MAX_SPEECH: i64 = 20 * SAMPLE_RATE as i64 - 2 * PAD;
const MIN_SPLIT_SILENCE: i64 = 1568; // 98 ms

#[derive(Default)]
struct Cutter {
    start: Option<i64>,
    silence_start: Option<i64>,
    best_pause: Option<(i64, i64)>,
    /// A finished piece whose end padding depends on how soon the next one starts.
    pending: Option<(i64, i64)>,
    last_end: i64,
    done: Vec<(i64, i64)>,
}

impl Cutter {
    fn accept(&mut self, start: i64, end: i64) {
        let mut padded = self.last_end.max(start - PAD);
        if let Some((previous_start, previous_end)) = self.pending {
            let end_pad = PAD.min((start - previous_end) / 2);
            self.last_end = previous_end + end_pad;
            self.done.push((previous_start, self.last_end));
            padded = start - end_pad;
        }
        self.pending = Some((padded, end));
    }

    fn drain(&mut self, sample: i64) {
        let Some((start, end)) = self.pending else { return };
        let mut padding = PAD;
        match self.start {
            Some(next) if next < end + 2 * PAD => {
                if self.silence_start.unwrap_or(sample) - next <= MIN_SPEECH {
                    return;
                }
                padding = padding.min((next - end) / 2);
            }
            _ if sample < end + 2 * PAD => return,
            _ => {}
        }
        self.pending = None;
        self.last_end = end + padding;
        self.done.push((start, self.last_end));
    }

    /// Speech that has gone on too long is cut at its longest pause.
    fn split(&mut self, probability: f32, sample: i64) {
        let Some(start) = self.start else { return };
        if sample - start <= MAX_SPEECH - HOP as i64 {
            return;
        }
        let (end, next) = match self.best_pause {
            Some(pause) => (pause.0, Some(pause.1)),
            None => {
                let quiet = self.silence_start.is_some() || probability < SILENCE_THRESHOLD;
                (sample, (!quiet).then_some(sample))
            }
        };
        self.silence_start = None;
        self.accept(start, end);
        self.start = next;
        self.best_pause = None;
    }

    fn process(&mut self, probability: f32, sample: i64) {
        if probability >= THRESHOLD {
            if let Some(silence) = self.silence_start.take() {
                let duration = sample - silence;
                if duration > MIN_SPLIT_SILENCE && self.best_pause.is_none_or(|(a, b)| duration > b - a) {
                    self.best_pause = Some((silence, sample));
                }
            }
            self.start.get_or_insert(sample);
        }
        self.split(probability, sample);
        if let Some(start) = self.start
            && probability < SILENCE_THRESHOLD
        {
            let silence = *self.silence_start.get_or_insert(sample);
            if sample - silence >= MIN_SILENCE {
                if silence - start > MIN_SPEECH {
                    self.accept(start, silence);
                }
                (self.start, self.silence_start, self.best_pause) = (None, None, None);
            }
        }
        self.drain(sample);
    }

    fn finish(&mut self, length: i64) {
        if let Some(start) = self.start
            && length - start > MIN_SPEECH
        {
            self.accept(start, length);
        }
        if let Some((start, end)) = self.pending.take() {
            self.done.push((start, length.min(end + PAD)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_speech_is_cut_at_pauses() {
        // 15 s of speech, half a second of quiet, 15 s of speech
        let frames = |seconds: f32, p: f32| vec![p; (seconds * 16000.0 / HOP as f32) as usize];
        let probabilities = [frames(15.0, 0.9), frames(0.5, 0.0), frames(15.0, 0.9)].concat();
        let pieces = segments(&probabilities, probabilities.len() * HOP);
        assert_eq!(pieces.len(), 2, "{pieces:?}");
        assert!(pieces.iter().all(|(a, b)| b - a <= 20 * SAMPLE_RATE));
    }
}
