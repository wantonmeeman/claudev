//! `cargo run --example transcribe -- <onnxruntime library> <model folder> <voice detector> a.wav ...`
use std::path::Path;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut recognizer =
        claudev::asr::Recognizer::load(Path::new(&args[0]), Path::new(&args[1]), Path::new(&args[2]))?;
    for wav in &args[3..] {
        let bytes = std::fs::read(wav).map_err(|e| e.to_string())?;
        let audio = claudev::wav::samples(&bytes).ok_or("not a WAV file")?;
        let started = std::time::Instant::now();
        let text = recognizer.recognize(&audio)?;
        println!("{:.2} s | {text}", started.elapsed().as_secs_f32());
    }
    Ok(())
}
