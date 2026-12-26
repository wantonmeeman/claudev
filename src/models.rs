//! Where the speech model and ONNX Runtime are, fetching the model the first time.
use crate::terminals::{home, run_dir};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::PathBuf;

/// A file at a pinned revision with a known checksum, so an upload upstream cannot change what runs here.
struct File {
    repository: &'static str,
    revision: &'static str,
    name: &'static str,
    bytes: u64,
    sha256: &'static str,
}

const fn parakeet(name: &'static str, bytes: u64, sha256: &'static str) -> File {
    File { repository: "istupakov/parakeet-tdt-0.6b-v2-onnx", revision: "13288b36e8b7a7e90d46f10cae60d9c5ec7b1d45",
           name, bytes, sha256 }
}

const FILES: [File; 4] = [
    parakeet("encoder-model.int8.onnx", 636_386_400,
             "4aa078000b297e76b2620d1d07becfb1fd612971845fd3e27fcca35e9114d89d"),
    parakeet("decoder_joint-model.int8.onnx", 9_716_793,
             "097d6c656ab40d266b8030c369a4d836934cb7f3aaea7b8827a37784a1b6ee19"),
    parakeet("vocab.txt", 9_384, "ec182b70dd42113aff6c5372c75cac58c952443eb22322f57bbd7f53977d497d"),
    File { repository: "istupakov/silero-vad-onnx", revision: "4eb445749f1adca3812a6a971e870c7d344d733d",
           name: "silero_vad.onnx", bytes: 2_204_103,
           sha256: "f6f4407b41e05e277e7f5cfd9b9ae957b1dfe763c6076a934734c0b448e09b31" },
];

impl File {
    /// Where it goes when this program downloads it.
    fn own_path(&self) -> PathBuf {
        run_dir().join("models").join(self.revision).join(self.name)
    }

    /// An earlier download, ours or in the usual Hugging Face cache.
    fn find(&self) -> Option<PathBuf> {
        let cached = home().join(".cache/huggingface/hub")
            .join(format!("models--{}", self.repository.replace('/', "--")))
            .join("snapshots").join(self.revision).join(self.name);
        [cached, self.own_path()].into_iter().find(|path| path.exists())
    }

    /// Download, telling `read` about each piece. Kept only if the checksum is right.
    fn download(&self, read: &mut dyn FnMut(u64)) -> Result<PathBuf, String> {
        let path = self.own_path();
        let url = format!("https://huggingface.co/{}/resolve/{}/{}", self.repository, self.revision, self.name);
        let part = path.with_extension("part"); // so a broken download is not taken for the real thing
        let mut save = || -> Result<(), Box<dyn std::error::Error>> {
            std::fs::create_dir_all(path.parent().ok_or("no folder")?)?;
            let mut body = ureq::get(&url).call()?.into_body();
            let (mut from, mut to) = (body.as_reader(), std::fs::File::create(&part)?);
            let (mut hash, mut buffer) = (Sha256::new(), vec![0u8; 1 << 16]);
            loop {
                let length = from.read(&mut buffer)?;
                if length == 0 {
                    break;
                }
                hash.update(&buffer[..length]);
                to.write_all(&buffer[..length])?;
                read(length as u64);
            }
            let got: String = hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
            if got != self.sha256 {
                return Err("the file is incomplete or not the expected one".into());
            }
            std::fs::rename(&part, &path)?;
            Ok(())
        };
        save().map_err(|error| {
            let _ = std::fs::remove_file(&part);
            format!("could not download {url}: {error}. Check the connection and start again.")
        })?;
        Ok(path)
    }
}

/// How much is still to be downloaded, in bytes.
pub fn missing() -> u64 {
    FILES.iter().filter(|file| file.find().is_none()).map(|file| file.bytes).sum()
}

/// (folder holding the Parakeet model, the voice detector file). Downloads what is missing, and says so.
pub fn speech(tell: &dyn Fn(&str)) -> Result<(PathBuf, PathBuf), String> {
    let total = missing();
    if total > 0 {
        tell(&format!("First-time setup: downloading the speech model ({} MB) to {}. This happens only once.",
                      total / 1_000_000, run_dir().join("models").display()));
    }
    let (mut done, mut reported) = (0u64, 0);
    let mut progress = |length: u64| {
        done += length;
        let tenths = done * 10 / total.max(1);
        if tenths > reported {
            reported = tenths;
            tell(&format!("  {}% of {} MB", tenths * 10, total / 1_000_000));
        }
    };
    let mut paths = Vec::new();
    for file in &FILES {
        paths.push(match file.find() {
            Some(path) => path,
            None => file.download(&mut progress)?,
        });
    }
    if total > 0 {
        tell("Download finished.");
    }
    let folder = paths[0].parent().ok_or("no folder")?.to_path_buf();
    Ok((folder, paths[3].clone()))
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
    let beside = || Some(crate::console::program_dir()?.join(name));
    std::env::var_os("ORT_DYLIB_PATH").map(PathBuf::from).or_else(beside).filter(|path| path.exists())
        .ok_or_else(|| format!("{name} is missing: run the installer again"))
}
