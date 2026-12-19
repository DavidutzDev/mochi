{
  description = "Mochi, a desktop shell built around a central island";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

    # Pinned through flake.lock. Update with `nix flake update quickshell`.
    quickshell = {
      url = "git+https://git.outfoxxed.me/quickshell/quickshell";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      quickshell,
      ...
    }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system} system);
    in
    {
      packages = forAllSystems (
        pkgs: system: {
          default = self.packages.${system}.mochi;
          mochi = pkgs.callPackage ./packaging/nix/package.nix {
            quickshell = quickshell.packages.${system}.default;
          };
          # The latest release, already built, once the release workflow has
          # recorded one in packaging/nix/release.json: nothing compiles.
          #   programs.mochi.package = inputs.mochi.packages.${system}.mochi-bin;
        }
        // nixpkgs.lib.optionalAttrs (builtins.pathExists ./packaging/nix/release.json) {
          mochi-bin = pkgs.callPackage ./packaging/nix/package-bin.nix {
            quickshell = quickshell.packages.${system}.default;
          };
        }
        // {
          # The plugin SDK's API documentation: the package's source and
          # vendored crates, with `cargo doc` instead of the build.
          sdk-docs = self.packages.${system}.mochi.overrideAttrs {
            pname = "mochi-sdk-docs";
            buildPhase = ''
              runHook preBuild
              cargo doc --offline --no-deps -p mochi-sdk -p mochi-protocol
              runHook postBuild
            '';
            doCheck = false;
            installPhase = "cp -r target/doc $out";
            postInstall = "";
          };
          # The documentation site, from docs/book. Its pages include the
          # modules' settings.toml files, so it needs the whole source. The
          # SDK's API documentation goes under api/.
          docs = pkgs.runCommand "mochi-docs" { nativeBuildInputs = [ pkgs.mdbook ]; } ''
            cp -r ${self} source
            chmod -R u+w source
            mdbook build source/docs/book --dest-dir $out
            cp -r ${self.packages.${system}.sdk-docs} $out/api
          '';
        }
      );

      # `nix flake check` builds the package, which runs the test suite, the
      # documentation site, and what the NixOS module installs.
      checks = forAllSystems (
        _: system: {
          package = self.packages.${system}.mochi;
          docs = self.packages.${system}.docs;
          # The user units a NixOS system with `programs.mochi` gets.
          nixos-module =
            (nixpkgs.lib.nixosSystem {
              modules = [
                self.nixosModules.default
                {
                  nixpkgs.hostPlatform = system;
                  boot.isContainer = true;
                  system.stateVersion = "25.11";
                  programs.mochi.enable = true;
                }
              ];
            }).config.environment.etc."systemd/user".source;
        }
      );

      devShells = forAllSystems (
        pkgs: system: {
          default = pkgs.mkShell {
            packages = [
              # Rust
              pkgs.cargo
              pkgs.rustc
              pkgs.clippy
              pkgs.rustfmt
              pkgs.rust-analyzer

              # Native dependencies: libpulse for the OSD module, dbus for zbus,
              # PAM and xkbcommon for the lock screen
              pkgs.pkg-config
              pkgs.libpulseaudio
              pkgs.dbus
              pkgs.linux-pam
              pkgs.libxkbcommon

              # The GPUI interface: Wayland, the wgpu renderer and fonts
              pkgs.wayland
              pkgs.vulkan-loader
              pkgs.fontconfig
              pkgs.freetype

              # The documentation site: `mdbook serve docs/book`
              pkgs.mdbook

              # The Python example plugin and its test
              pkgs.python3

              # UI
              quickshell.packages.${system}.default
              # qmlls and qmlformat, built against the same Qt as Quickshell
              pkgs.kdePackages.qtdeclarative

              # Visual checks: screenshots, recordings and real pointer events
              pkgs.grim
              pkgs.wlrctl
              pkgs.wf-recorder

              # The GPUI port's tools/ui: a headless Sway with two outputs to
              # run both renderers in, and side-by-side comparisons.
              pkgs.sway-unwrapped
              pkgs.imagemagick
              pkgs.ffmpeg
              # Keys for the views tools/ui/pointer.sh clicks into:
              # `wtype -s 300 text`, `wtype -s 300 -k Return`. The -s waits
              # for the new virtual keyboard's keymap to reach the client.
              pkgs.wtype
            ];

            # wgpu and the Wayland client load these with dlopen.
            LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath [
              pkgs.wayland
              pkgs.vulkan-loader
              pkgs.libxkbcommon
              pkgs.fontconfig
              pkgs.freetype
            ];
            RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";
            # Inter and the icon font, as the package has them.
            MOCHI_FONTS = "${pkgs.callPackage ./packaging/nix/fonts.nix { }}";
          };
        }
      );

      # `pkgs.mochi`, built against the pinned Quickshell.
      overlays.default = final: _: {
        mochi = final.callPackage ./packaging/nix/package.nix {
          quickshell = quickshell.packages.${final.stdenv.hostPlatform.system}.default;
        };
      };

      # `lib.buildPlugin pkgs { src = ./.; }`: a Rust plugin built with Nix,
      # as the directory mochid reads. For plugins' own flakes, and what the
      # home-manager module uses for `plugins.<id>.src`.
      lib.buildPlugin = pkgs: import ./packaging/nix/build-plugin.nix { inherit pkgs; };

      # `lib.buildUi pkgs { plugins = { pomodoro = <plugin dir>; }; }`: mochi-ui
      # with the native view crates of these plugins compiled in, as
      # `mochi plugins install` builds it. null when none has one. The
      # home-manager module uses it for plugins Nix builds.
      lib.buildUi =
        pkgs:
        import ./packaging/nix/build-ui.nix {
          inherit pkgs;
          src = self;
        };

      # `programs.mochi` for home-manager and NixOS, using this flake's
      # package unless `programs.mochi.package` says otherwise.
      homeModules.default =
        { lib, pkgs, ... }:
        {
          imports = [ ./packaging/nix/hm-module.nix ];
          programs.mochi.package = lib.mkDefault self.packages.${pkgs.stdenv.hostPlatform.system}.mochi;
          programs.mochi.source = lib.mkDefault self;
        };

      nixosModules.default =
        { lib, pkgs, ... }:
        {
          imports = [ ./packaging/nix/nixos-module.nix ];
          programs.mochi.package = lib.mkDefault self.packages.${pkgs.stdenv.hostPlatform.system}.mochi;
        };

      formatter = forAllSystems (pkgs: _: pkgs.nixfmt);
    };
}
