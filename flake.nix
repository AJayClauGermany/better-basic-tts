{
  description = "Better Basic TTS: a small, local text-to-speech controller";

  # The channel tarball rather than a GitHub URL: the same nixpkgs, always at
  # a revision the binary cache has finished building.
  inputs.nixpkgs.url = "https://channels.nixos.org/nixos-unstable/nixexprs.tar.xz";

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      packages = forAllSystems (
        pkgs:
        let
          better-basic-tts = pkgs.callPackage ./nix/package.nix { };
          withEngines =
            engines: pkgs.callPackage ./nix/with-engines.nix { inherit better-basic-tts engines; };
          piper = voices: pkgs.callPackage ./nix/engines/piper.nix { inherit voices; };
          kitten = pkgs.callPackage ./nix/engines/kitten.nix { espeak-ng = better-basic-tts.espeak; };
          # `voices` can be changed with `.override`.
          withVoices = pkgs.lib.makeOverridable;
        in
        {
          inherit better-basic-tts;
          default = better-basic-tts;
          with-piper = withVoices (
            {
              voices ? [ ],
            }:
            withEngines [ (piper voices) ]
          ) { };
          with-kitten = withEngines kitten;
          with-all = withVoices (
            {
              voices ? [ ],
            }:
            withEngines ([ (piper voices) ] ++ kitten)
          ) { };
        }
      );

      devShells = forAllSystems (pkgs: {
        default = pkgs.mkShell {
          inputsFrom = [ self.packages.${pkgs.stdenv.hostPlatform.system}.better-basic-tts ];
          packages = with pkgs; [
            clippy
            rustfmt
            espeak-ng
          ];
        };
      });
    };
}
