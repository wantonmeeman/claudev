"""Host half of claudev voice. Started by the desktop client over SSH.

Turns your speech into text, hands it to the terminals, and passes their replies back to be read aloud.
stdin,  one JSON object per line: {"type":"audio","wav":<base64>} | {"type":"text","text":..} | {"type":"interrupt"}
stdout, one JSON object per line: {"type":"ready"|"heard"|"say"|"alert"|"focus"|"done"|"error", "text":..}
"""
import base64
import io
import json
import sys
import threading
import time
import wave

import numpy as np

from commands import as_sent, heard_parts, remove_fillers
from terminals import RUN, VERSION, Terminals, private_dir

LONG_AUDIO = 25 * 16000  # Parakeet needs speech split above about this many samples

out_lock = threading.Lock()


def emit(kind, text="", **extra):
    with out_lock:
        # ensure_ascii keeps the line safe whatever code page the SSH channel uses
        sys.stdout.write(json.dumps({"type": kind, "text": text, **extra}) + "\n")
        sys.stdout.flush()


def samples(wav_base64):
    """The client always records 16 kHz mono 16-bit, which is what the model wants."""
    with wave.open(io.BytesIO(base64.b64decode(wav_base64))) as wav:
        frames = wav.readframes(wav.getnframes())
    return np.frombuffer(frames, dtype=np.int16).astype(np.float32) / 32768


def load_recognizer():
    import onnx_asr
    import onnxruntime

    options = onnxruntime.SessionOptions()
    options.intra_op_num_threads = 4  # measured: 0.9 s per phrase, against 2.1 s with 8
    # Idle threads sleep instead of busy-waiting: about 30% faster here, with other programs using the CPU.
    options.add_session_config_entry("session.intra_op.allow_spinning", "0")
    model = onnx_asr.load_model("nemo-parakeet-tdt-0.6b-v2", quantization="int8", sess_options=options)
    model.recognize(np.zeros(16000, dtype=np.float32), sample_rate=16000)  # warm up
    split = []

    def recognize(audio):
        if len(audio) <= LONG_AUDIO:
            return model.recognize(audio, sample_rate=16000)
        if not split:
            split.append(model.with_vad(onnx_asr.load_vad("silero")))
        return " ".join(s.text for s in split[0].recognize(audio, sample_rate=16000))

    return recognize


def serve(recognize, terminals):
    """Handle the desktop's messages until it disconnects."""
    for line in sys.stdin:
        try:
            msg = json.loads(line)
            if msg["type"] == "interrupt":
                terminals.interrupt()
                continue
            text = raw = msg.get("text", "")
            if msg["type"] == "audio":
                raw = recognize(samples(msg["wav"]))
                text = remove_fillers(raw)
            if not text.strip():
                emit("error", "I didn't catch that.", parts=heard_parts(raw))
                continue
            emit("heard", as_sent(text), parts=heard_parts(raw), raw=raw)
            terminals.handle(text, msg.get("autosend", True))
        except Exception as error:  # one bad recording must not end the session
            emit("error", f"Bridge error: {error}")


def watch(terminals):
    """Pick up terminals as they open."""
    while True:
        terminals.scan()
        time.sleep(1)


def main():
    sys.stdin.reconfigure(encoding="utf-8-sig")  # PowerShell may prefix a byte order mark
    private_dir(RUN)
    recognize = load_recognizer()
    terminals = Terminals(emit)
    terminals.scan()
    threading.Thread(target=watch, args=(terminals,), daemon=True).start()
    emit("ready", version=VERSION)
    serve(recognize, terminals)


if __name__ == "__main__":
    main()
