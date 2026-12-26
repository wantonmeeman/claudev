//! Where the speech model and ONNX Runtime are, fetching the model the first time.
use crate::terminals::{home, run_dir};
use std::path::PathBuf;

/// Pinned, so an upload upstream cannot change what runs here.
const PARAKEET: (&str, &str) = ("istupakov/parakeet-tdt-0.6b-v2-onnx", "13288b36e8b7a7e90d46f10cae60d9c5ec7b1d45");
const SILERO: (&str, &str) = ("istupakov/silero-vad-onnx", "4eb445749f1adca3812a6a971e870c7d344d733d");

/// A file from a Hugging Face repository: from the usual cache if already there, else downloaded.
fn fetch((repository, revision): (&str, &str), file: &str) -> Result<PathBuf, String> {
    let cached = home().join(".cache/huggingface/hub")
        .join(format!("models--{}", repository.replace('/', "--")))
        .join("snapshots").join(revision).join(file);
    if cached.exists() {
        return Ok(cached);
    }
    let path = run_dir().join("models").join(revision).join(file);
    if path.exists() {
        return Ok(path);
    }
    let url = format!("https://huggingface.co/{repository}/resolve/{revision}/{file}");
    eprintln!("Downloading {file}...");
    let save = || -> Result<(), Box<dyn std::error::Error>> {
        std::fs::create_dir_all(path.parent().ok_or("no folder")?)?;
        let part = path.with_extension("part"); // so a broken download is not taken for the real thing
        let mut body = ureq::get(&url).call()?.into_body();
        std::io::copy(&mut body.as_reader(), &mut std::fs::File::create(&part)?)?;
        std::fs::rename(&part, &path)?;
        Ok(())
    };
    save().map_err(|error| format!("could not download {url}: {error}"))?;
    Ok(path)
}

/// (folder holding the Parakeet model, the voice detector file)
pub fn speech() -> Result<(PathBuf, PathBuf), String> {
    let mut folder = PathBuf::new();
    for file in ["encoder-model.int8.onnx", "decoder_joint-model.int8.onnx", "vocab.txt"] {
        folder = fetch(PARAKEET, file)?.parent().ok_or("no folder")?.to_path_buf();
    }
    Ok((folder, fetch(SILERO, "silero_vad.onnx")?))
}

/// The ONNX Runtime library: named by ORT_DYLIB_PATH, or next to this program.
pub fn runtime() -> Result<PathBuf, String> {
    let name = if cfg!(windows) {
        "onnxruntime.dll"
    } else if cfg!(target_os = "macos") {
        "libonnxruntime.dylib"
    } else {
        "libonnxruntime.so"
    };
    let beside = || Some(std::env::current_exe().ok()?.parent()?.join(name));
    std::env::var_os("ORT_DYLIB_PATH").map(PathBuf::from).or_else(beside).filter(|path| path.exists())
        .ok_or_else(|| format!("{name} is missing: run the installer again"))
}
