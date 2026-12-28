#!/usr/bin/env python3
"""KittenTTS adapter for Better Basic TTS (persistent engine protocol).

KittenTTS is a small neural text-to-speech model that runs on the CPU.
Everything happens locally; the model is downloaded once from Hugging Face
and cached.

Setup (a virtual environment keeps it out of your system Python):

    python3 -m venv ~/.local/share/better-basic-tts/kitten
    ~/.local/share/better-basic-tts/kitten/bin/pip install --no-deps kittenml
    ~/.local/share/better-basic-tts/kitten/bin/pip install onnxruntime espeakng_loader phonemizer soundfile numpy huggingface_hub

Then add to the settings file (Settings -> General -> Open file):

    [[engines]]
    id = "kitten"
    name = "KittenTTS"
    program = "/home/YOU/.local/share/better-basic-tts/kitten/bin/python"
    args = ["/path/to/contrib/engines/kitten_tts.py"]
    persistent = true

Optional arguments: --model KittenML/kitten-tts-mini-0.8 (larger, better; also
a directory with the model's files), --voice Bella (default voice).

On NixOS there is nothing to set up: the flake's `with-kitten` package has all
of this, model included.

Protocol: one JSON object per line on stdin, one JSON answer per line on
stdout. See crates/core/src/engine/command.rs.
"""

import argparse
import json
import os
import select
import sys

SAMPLE_RATE = 24000


def load_model(name, threads):
    import onnxruntime
    from kittenml import KittenTTS

    options = onnxruntime.SessionOptions()
    options.intra_op_num_threads = threads
    options.inter_op_num_threads = 1
    # By default idle threads spin while they wait for work, which costs
    # battery for a speed-up nobody can hear.
    options.add_session_config_entry("session.intra_op.allow_spinning", "0")
    # Memory is given back rather than kept for the longest sentence so far.
    options.enable_cpu_mem_arena = False

    # KittenTTS has no way to pass these on, so they are slipped in.
    create = onnxruntime.InferenceSession

    def create_with_options(path, **_):
        return create(path, sess_options=options, providers=["CPUExecutionProvider"])

    onnxruntime.InferenceSession = create_with_options
    try:
        return KittenTTS(name)
    finally:
        onnxruntime.InferenceSession = create


def requests(idle_seconds):
    """Lines from stdin, until it closes or nothing came for a while."""
    buffer = b""
    while True:
        while b"\n" in buffer:
            line, buffer = buffer.split(b"\n", 1)
            if line.strip():
                yield json.loads(line)
        if os.name == "posix" and idle_seconds > 0:
            if not select.select([0], [], [], idle_seconds)[0]:
                return
        chunk = os.read(0, 65536)
        if not chunk:
            return
        buffer += chunk


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--model", default="KittenML/kitten-tts-nano-0.8-int8")
    parser.add_argument("--voice", default=None, help="default voice")
    parser.add_argument(
        "--threads",
        type=int,
        default=min(2, os.cpu_count() or 1),
        help="processor threads to use (default: 2)",
    )
    parser.add_argument(
        "--idle-exit",
        type=float,
        default=300,
        metavar="SECONDS",
        help="quit after this long without a request, to free the memory; "
        "the app starts the program again when needed (0: never)",
    )
    args = parser.parse_args()

    # The protocol owns stdout; anything a library prints (KittenTTS itself
    # does) goes to stderr.
    answers = os.fdopen(os.dup(1), "w", encoding="utf-8")
    os.dup2(2, 1)

    def answer(obj):
        answers.write(json.dumps(obj) + "\n")
        answers.flush()

    model = None
    voices = None

    for request in requests(args.idle_exit):
        try:
            if voices is None:
                # Without loading the model: this is asked at every start.
                from kittenml.repo import resolve_repo

                voices = list(resolve_repo(args.model)[2]["voice_aliases"])
            if request.get("voices"):
                listed = [{"id": v, "name": v, "language": "en"} for v in voices]
                answer({"ok": True, "voices": listed})
                continue
            if model is None:
                model = load_model(args.model, args.threads)

            import numpy as np
            import soundfile as sf

            voice = request.get("voice")
            if voice not in voices:
                voice = args.voice if args.voice in voices else voices[0]
            speed = max(0.1, float(request.get("rate") or 1.0))
            audio = model.generate(request["text"], voice=voice, speed=speed)
            audio = np.asarray(audio, dtype=np.float32).reshape(-1)
            audio = audio * float(request.get("volume", 1.0))
            sf.write(request["output"], audio, SAMPLE_RATE, subtype="PCM_16")
            answer({"ok": True})
        except Exception as error:  # report, stay alive for the next request
            answer({"ok": False, "error": f"{type(error).__name__}: {error}"})


if __name__ == "__main__":
    main()
