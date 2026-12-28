# KittenTTS, a very small neural speech synthesiser that runs on the CPU, with
# its eight English voices: entries for `with-engines.nix`, one for each size.
{
  lib,
  # Best without its MBROLA voices, which alone take 650 MB.
  espeak-ng,
  fetchPypi,
  fetchurl,
  linkFarm,
  python3,
  stdenv,
}:

let
  # KittenTTS turns text into phonemes with eSpeak NG and expects a Python
  # package that carries a copy of it. This is that package's interface, for
  # the one there is already.
  espeakngLoader =
    ps:
    ps.buildPythonPackage {
      pname = "espeakng-loader";
      version = "0.2.4";
      pyproject = false;
      dontUnpack = true;
      installPhase = ''
        mkdir -p $out/${ps.python.sitePackages}/espeakng_loader
        cat > $out/${ps.python.sitePackages}/espeakng_loader/__init__.py <<EOF
        def get_library_path():
            return "${lib.getLib espeak-ng}/lib/libespeak-ng${stdenv.hostPlatform.extensions.sharedLibrary}"


        def get_data_path():
            return "${espeak-ng}/share/espeak-ng-data"
        EOF
      '';
    };

  phonemizer =
    ps:
    (ps.phonemizer.override { inherit espeak-ng; }).overridePythonAttrs {
      doCheck = false;
    };

  # Declares everything its large models need (PyTorch and more, several GB),
  # but loads it only for those. The small ones get by with this.
  kittenml =
    ps:
    ps.buildPythonPackage rec {
      pname = "kittenml";
      version = "0.9.9";
      pyproject = true;
      src = fetchPypi {
        inherit pname version;
        hash = "sha256-9zmvITj5CTfWEsAXpM0ER+vXTxXWU+TtmJtixytC20U=";
      };
      build-system = [ ps.setuptools ];
      dependencies = [
        (espeakngLoader ps)
        ps.huggingface-hub
        ps.numpy
        ps.onnxruntime
        (phonemizer ps)
        ps.soundfile
      ];
      dontCheckRuntimeDeps = true;
      # The tests are for the large models.
      doCheck = false;
      pythonImportsCheck = [
        "kittenml.get_model"
        "kittenml.kittentts_legacy.onnx_model"
      ];
      meta.license = lib.licenses.asl20;
    };
  python = python3.withPackages (ps: [ (kittenml ps) ]);

  # Both are Apache 2.0.
  model =
    repository: revision: files:
    linkFarm repository (
      lib.mapAttrs (
        file: hash:
        fetchurl {
          url = "https://huggingface.co/KittenML/${repository}/resolve/${revision}/${file}";
          inherit hash;
        }
      ) files
    );
  # 80 MB, sounds better.
  mini = model "kitten-tts-mini-0.8" "c02725660cea441db4c383af69f1f26f5cd00947" {
    "config.json" = "sha256-axYLybGeJOyyHoS8FPin2iH99H7HLUJFC8XPUUthgEo=";
    "kitten_tts_mini_v0_8.onnx" = "sha256-D1u65PxIAMmNvFRKh+z6eVEN4vuCItsw0S5b/pF335E=";
    "voices.npz" = "sha256-QK0mOJUrd7ey8wEn4mCOFp/GndJWtTvYqqNAmjMZPEI=";
  };
  # 25 MB, more than twice as fast.
  nano = model "kitten-tts-nano-0.8-int8" "84781d74e29ee25217551556398b42f80593a813" {
    "config.json" = "sha256-tmAGzL7M1N5fw8knIFnEf1cl33IV/YiXhcA2AmUvq2Q=";
    "kitten_tts_nano_v0_8.onnx" = "sha256-97Cvy+6ShwsyuOAnbYVblU3CVHDJ8FGzdqx+7lN8dvw=";
    "voices.npz" = "sha256-iqfO4jWrsHOctR5lWWhfZaTazZVWiDPQVpmxYz9Rmz8=";
  };

  engine = id: name: files: {
    inherit id name;
    program = "${python}/bin/python3";
    args = [
      "${../../contrib/engines/kitten_tts.py}"
      "--model"
      "${files}"
    ];
    persistent = true;
  };
in
[
  (engine "kitten" "KittenTTS" mini)
  (engine "kitten-nano" "KittenTTS nano" nano)
]
