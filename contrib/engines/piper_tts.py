#!/usr/bin/env python3
"""Piper adapter for Better Basic TTS (persistent engine protocol).

Piper is a small neural text-to-speech system that runs on the CPU, several
times faster than real time even on modest laptops.

On NixOS there is nothing to set up: the flake's `with-piper` package has all
of this. Elsewhere (a virtual environment keeps it out of your system Python):

    python3 -m venv ~/.local/share/better-basic-tts/piper
    ~/.local/share/better-basic-tts/piper/bin/pip install piper-tts
    mkdir -p ~/.local/share/piper-voices && cd ~/.local/share/piper-voices
    ~/.local/share/better-basic-tts/piper/bin/python -m piper.download_voices en_US-ljspeech-medium

Then add to the settings file (Settings -> General -> Open file):

    [[engines]]
    id = "piper"
    name = "Piper"
    program = "/home/YOU/.local/share/better-basic-tts/piper/bin/python"
    args = ["/path/to/contrib/engines/piper_tts.py"]
    persistent = true
    voices_dir = "~/.local/share/piper-voices"

More voices: https://rhasspy.github.io/piper-samples/ (put the .onnx and the
.onnx.json file into ~/.local/share/piper-voices, which is what "Open folder"
in the settings opens).

Protocol: one JSON object per line on stdin, one JSON answer per line on
stdout. See crates/core/src/engine/command.rs.
"""

import argparse
import json
import os
import select
import sys
import wave
from pathlib import Path


def find_voices(directories):
    """Voice files by name; the first directory that has a name wins."""
    voices = {}
    for directory in directories:
        for model in sorted(Path(directory).expanduser().glob("**/*.onnx")):
            if model.with_name(model.name + ".json").exists():
                voices.setdefault(model.stem, model)
    return voices


def load_voice(model, threads):
    import onnxruntime
    from piper import PiperVoice
    from piper.config import PiperConfig

    options = onnxruntime.SessionOptions()
    options.intra_op_num_threads = threads
    options.inter_op_num_threads = 1
    # By default idle threads spin while they wait for work, which costs
    # battery for a speed-up nobody can hear.
    options.add_session_config_entry("session.intra_op.allow_spinning", "0")
    # Memory is given back rather than kept for the longest sentence so far.
    options.enable_cpu_mem_arena = False
    session = onnxruntime.InferenceSession(
        str(model), sess_options=options, providers=["CPUExecutionProvider"]
    )
    with open(f"{model}.json", encoding="utf-8") as file:
        config = PiperConfig.from_dict(json.load(file))
    return PiperVoice(session=session, config=config)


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
    parser.add_argument(
        "--voices",
        action="append",
        default=[],
        metavar="DIR",
        help="directory with voices (may be repeated)",
    )
    parser.add_argument(
        "--threads",
        type=int,
        default=min(2, os.cpu_count() or 1),
        help="processor threads to use (default: 2; more hardly helps)",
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

    # The protocol owns stdout; anything a library prints goes to stderr.
    answers = os.fdopen(os.dup(1), "w", encoding="utf-8")
    os.dup2(2, 1)

    def answer(obj):
        answers.write(json.dumps(obj) + "\n")
        answers.flush()

    directories = args.voices + ["~/.local/share/piper-voices"]
    loaded = (None, None)

    for request in requests(args.idle_exit):
        try:
            voices = find_voices(directories)
            if request.get("voices"):
                # Without loading a model: this is asked at every start.
                listed = [
                    # en_US-ljspeech-medium -> "ljspeech medium", en-US
                    {
                        "id": name,
                        "name": " ".join(name.split("-")[1:]) or name,
                        "language": name.split("-")[0].replace("_", "-"),
                    }
                    for name in voices
                ]
                answer({"ok": True, "voices": listed})
                continue
            if not voices:
                raise RuntimeError(f"no voices found in {', '.join(directories)}")

            name = request.get("voice")
            if name not in voices:
                name = next(iter(voices))
            if loaded[0] != name:
                # One at a time, and the old one goes first.
                loaded = (None, None)
                loaded = (name, load_voice(voices[name], args.threads))
            voice = loaded[1]

            from piper import SynthesisConfig

            rate = max(0.1, float(request.get("rate") or 1.0))
            config = SynthesisConfig(
                length_scale=voice.config.length_scale / rate,
                volume=float(request.get("volume", 1.0)),
            )
            with wave.open(request["output"], "wb") as file:
                voice.synthesize_wav(request["text"], file, syn_config=config)
            answer({"ok": True})
        except Exception as error:  # report, stay alive for the next request
            answer({"ok": False, "error": f"{type(error).__name__}: {error}"})


if __name__ == "__main__":
    main()
