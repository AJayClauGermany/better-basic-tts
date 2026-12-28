# Better Basic TTS with speech engines that are ready to use, in addition to
# eSpeak NG. The first one is what `engine = "auto"` picks.
{
  lib,
  makeWrapper,
  symlinkJoin,
  writers,
  better-basic-tts,

  # Entries as under [[engines]] in the settings file; see ./engines.
  engines,
}:

let
  # `callPackage` adds functions, which cannot be written to a file.
  entries = map (
    engine:
    removeAttrs engine [
      "override"
      "overrideDerivation"
    ]
  ) engines;
  file = writers.writeTOML "engines.toml" { engines = entries; };
in
symlinkJoin {
  name = "better-basic-tts-with-engines-${better-basic-tts.version}";
  paths = [ better-basic-tts ];
  nativeBuildInputs = [ makeWrapper ];
  postBuild = ''
    wrapProgram $out/bin/better-basic-tts --set-default BBTTS_ENGINES ${file}
  '';
  passthru = { inherit engines; };
  inherit (better-basic-tts) meta;
}
