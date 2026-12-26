//! The one audio format used here: 16 kHz mono 16-bit WAV.

/// The samples, between -1 and 1. Headers vary in length, so the "data" chunk is looked for.
pub fn samples(bytes: &[u8]) -> Option<Vec<f32>> {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let size = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().ok()?) as usize;
        let body = &bytes[at + 8..];
        if &bytes[at..at + 4] == b"data" {
            let data = &body[..size.min(body.len())];
            return Some(data.chunks_exact(2).map(|s| f32::from(i16::from_le_bytes([s[0], s[1]])) / 32768.0).collect());
        }
        at += 8 + size + size % 2; // chunks are padded to an even length
    }
    None
}

/// Wrap raw 16-bit samples in a WAV header.
pub fn from_pcm(pcm: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(44 + pcm.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    for field in [16u32, 0x0001_0001, 16_000, 32_000, 0x0010_0002] {
        out.extend_from_slice(&field.to_le_bytes()); // length; PCM, mono; rates; 2-byte samples, 16 bits
    }
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    out.extend_from_slice(pcm);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_longer_headers() {
        let wav = from_pcm(&[0, 0, 0, 0x40]);
        assert_eq!(samples(&wav), Some(vec![0.0, 0.5]));
        let mut longer = wav[..36].to_vec();
        longer.extend_from_slice(b"LIST\x03\0\0\0abc\0");
        longer.extend_from_slice(&wav[36..]);
        assert_eq!(samples(&longer), Some(vec![0.0, 0.5]));
        assert_eq!(samples(b"not audio"), None);
    }
}
