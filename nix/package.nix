{
  lib,
  stdenv,
  rustPlatform,
  makeWrapper,
  patchelf,
  pkg-config,
  alsa-lib,
  fontconfig,
  freetype,
  libGL,
  libx11,
  libxcb,
  libxkbcommon,
  vulkan-loader,
  wayland,
  espeak-ng,
  wl-clipboard,
}:

let
  # Opened while running rather than linked, so the linker does not record
  # where they are. The graphics drivers themselves come from the system.
  runtimeLibraries = [
    fontconfig
    libGL
    libx11
    libxkbcommon
    vulkan-loader
    wayland
  ];

  # Without the MBROLA voices, which alone take 650 MB, and without sound
  # output of its own: it only has to write audio data.
  espeak = espeak-ng.override {
    mbrolaSupport = false;
    pcaudiolibSupport = false;
  };
in
rustPlatform.buildRustPackage {
  pname = "better-basic-tts";
  version = (lib.importTOML ../Cargo.toml).workspace.package.version;

  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../crates
      ../packaging/linux
    ];
  };
  cargoLock.lockFile = ../Cargo.lock;
  cargoBuildFlags = [
    "-p"
    "better-basic-tts"
  ];

  nativeBuildInputs = [
    makeWrapper
    patchelf
    pkg-config
  ];
  buildInputs = [
    alsa-lib
    fontconfig
    freetype
    libx11
    libxcb
    libxkbcommon
    wayland
  ];

  # CI runs the tests; several of them measure time, which a busy build
  # machine should not turn into a failed installation.
  doCheck = false;

  postInstall = ''
    install -Dm644 packaging/linux/better-basic-tts.desktop -t $out/share/applications
    install -Dm644 packaging/linux/better-basic-tts.svg -t $out/share/icons/hicolor/scalable/apps
  '';

  # eSpeak NG is the voice; wl-paste reads the selection on Wayland
  # compositors without the data-control protocol (GNOME). Suffixed, so that
  # what the user has installed wins.
  postFixup = ''
    patchelf --add-rpath ${lib.makeLibraryPath runtimeLibraries} $out/bin/better-basic-tts
    wrapProgram $out/bin/better-basic-tts \
      --suffix PATH : ${
        lib.makeBinPath [
          espeak
          wl-clipboard
        ]
      }
  '';

  passthru = { inherit espeak; };

  meta = {
    description = "A small, local text-to-speech controller";
    homepage = "https://github.com/AJayClauGermany/better-basic-tts";
    license = lib.licenses.boost;
    mainProgram = "better-basic-tts";
    platforms = lib.platforms.linux;
  };
}
