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
      packages = forAllSystems (pkgs: rec {
        better-basic-tts = pkgs.callPackage ./nix/package.nix { };
        with-piper = pkgs.callPackage ./nix/piper.nix { inherit better-basic-tts; };
        default = better-basic-tts;
      });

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
