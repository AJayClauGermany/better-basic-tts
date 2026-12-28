# Better Basic TTS with a natural-sounding voice, ready to use: Piper, a small
# neural speech synthesiser that runs on the CPU, and one English voice.
{
  lib,
  fetchurl,
  makeWrapper,
  piper-tts,
  python3,
  runCommand,
  symlinkJoin,
  writers,
  better-basic-tts,

  # Directories with Piper voices (*.onnx next to *.onnx.json); the first
  # voice of the first directory is the default. Voices in
  # ~/.local/share/piper-voices are found as well.
  voices ? [ ],
}:

let
  # The package in nixpkgs can also train voices, which takes PyTorch and
  # some 4 GB. Speaking does not.
  piper =
    (piper-tts.override {
      withAlignment = false;
      withHTTP = false;
      withJapanese = false;
      withTrain = false;
    }).overridePythonAttrs
      {
        doCheck = false;
        pythonImportsCheck = [ "piper" ];
      };
  python = python3.withPackages (ps: [ (ps.toPythonModule piper) ]);

  # LJ Speech, a public domain recording: free to use for anything.
  voice =
    file: hash:
    fetchurl {
      url = "https://huggingface.co/rhasspy/piper-voices/resolve/6992629d6fdfcf57cbf19cae34e747a532a390f6/en/en_US/ljspeech/medium/${file}";
      inherit hash;
    };
  defaultVoice = runCommand "piper-voice-ljspeech" { } ''
    mkdir $out
    ln -s ${voice "en_US-ljspeech-medium.onnx" "sha256-b1KnUeI0mr56dnNesJ3Bh1KYx36iNC/9L+95/4G4fyI="} $out/en_US-ljspeech-medium.onnx
    ln -s ${voice "en_US-ljspeech-medium.onnx.json" "sha256-FB1hLMCpXtfvwcqTa4RcI2SWfy6SF8Xb/PafxNbGWGA="} $out/en_US-ljspeech-medium.onnx.json
  '';

  engines = writers.writeTOML "engines.toml" {
    engines = [
      {
        id = "piper";
        name = "Piper";
        program = "${python}/bin/python3";
        args = [
          "${../contrib/engines/piper_tts.py}"
        ]
        ++ lib.concatMap (dir: [
          "--voices"
          "${dir}"
        ]) (voices ++ [ defaultVoice ]);
        persistent = true;
        # Where the adapter looks besides the directories above.
        voices_dir = "~/.local/share/piper-voices";
      }
    ];
  };
in
symlinkJoin {
  name = "better-basic-tts-piper-${better-basic-tts.version}";
  paths = [ better-basic-tts ];
  nativeBuildInputs = [ makeWrapper ];
  postBuild = ''
    wrapProgram $out/bin/better-basic-tts --set-default BBTTS_ENGINES ${engines}
  '';
  passthru = { inherit piper python engines; };
  inherit (better-basic-tts) meta;
}
