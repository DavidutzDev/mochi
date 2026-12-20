{
  lib,
  stdenv,
  rustPlatform,
  makeWrapper,
  installShellFiles,
  git,
  curl,
  gnutar,
  gzip,
  xz,
  python3,
  pkg-config,
  libpulseaudio,
  linux-pam,
  libxkbcommon,
  zstd,
  wayland,
  vulkan-loader,
  libGL,
  mesa,
  fontconfig,
  freetype,
  gpu-screen-recorder,
  callPackage,
  # The capture module records through gpu-screen-recorder. Turn this off
  # when `recorder` in [module.capture] names another one.
  withGpuScreenRecorder ? true,
}:

let
  workspace = (lib.importTOML ../../Cargo.toml).workspace.package;
  fonts = callPackage ./fonts.nix { };
  # mochi-ui loads these with dlopen: the Wayland client, wgpu's Vulkan
  # loader, GL through libglvnd where Vulkan can't draw, and fontconfig.
  uiLibraries = [
    wayland
    vulkan-loader
    libGL
    libxkbcommon
    fontconfig
    freetype
  ];
  # The lock face draws on mochi-lock's private display, which takes only
  # shared memory, so it renders on the CPU with Mesa's lavapipe.
  lavapipe = "${mesa}/share/vulkan/icd.d/lvp_icd.${stdenv.hostPlatform.uname.processor}.json";
in
rustPlatform.buildRustPackage {
  pname = "mochi";
  inherit (workspace) version;

  src = lib.fileset.toSource {
    root = ../../.;
    fileset = lib.fileset.unions [
      ../../Cargo.toml
      ../../Cargo.lock
      # The tour shows what patch releases changed.
      ../../CHANGELOG.md
      ../../crates
      ../../examples
      ../../modules
      ../../share
      ../../systemd
      # The gpui copies mochi-ui builds with, and a workspace member cargo
      # needs to load the workspace.
      ../../vendor
      ../../tools/ui/pointer
    ];
  };

  cargoLock.lockFile = ../../Cargo.lock;

  # The demo module is for working on Mochi; the tests drive it.
  buildNoDefaultFeatures = true;
  checkNoDefaultFeatures = false;

  nativeBuildInputs = [
    makeWrapper
    installShellFiles
    pkg-config
  ];
  # libpulse for the OSD module; PAM and xkbcommon for the lock screen; the
  # rest for mochi-ui.
  buildInputs = [
    libpulseaudio
    linux-pam
    zstd
  ]
  ++ uiLibraries;
  # The plugin installer's tests clone a repository of their own, and one
  # runs the Python example plugin.
  nativeCheckInputs = [
    git
    python3
  ];

  # mochi-ui again, in a cargo run of its own with the release-ui profile
  # (root Cargo.toml): smaller code, so less of it resident, and without
  # features only the backend asks for, like zbus on tokio's runtime with
  # its worker threads. The first run built a release mochi-ui as well, for
  # the tests. Packed relative relocations leave ld.so 20 KB to read instead
  # of 1.2 MB; glibc has them since 2.36.
  postBuild = ''
    cargo rustc -j "$NIX_BUILD_CORES" --offline --target ${stdenv.hostPlatform.rust.rustcTargetSpec} \
      --profile release-ui -p mochi-ui --bin mochi-ui \
      -- -C link-arg=-Wl,-z,pack-relative-relocs
  '';

  # The unit ships with /usr/bin paths; point them at this package. mochid
  # starts the mochi-ui next to it, and gets gpu-screen-recorder after the
  # user's PATH, so one installed system-wide wins.
  postInstall = ''
    # The release-ui mochi-ui from postBuild, over the release one.
    install -m755 target/${stdenv.hostPlatform.rust.cargoShortTarget}/release-ui/mochi-ui $out/bin/mochi-ui
    # Inter and the icon fonts, where mochi-ui and mochid look beside their
    # binaries.
    mkdir -p $out/share/mochi/fonts
    for font in ${fonts}/*; do
      ln -s "$(readlink -f "$font")" "$out/share/mochi/fonts/$(basename "$font")"
    done
    install -Dm644 systemd/mochid.service $out/lib/systemd/user/mochid.service
    substituteInPlace $out/lib/systemd/user/mochid.service \
      --replace-fail /usr/bin/ $out/bin/
    # mochi:// links, like a Bento install button on a web page.
    install -Dm644 share/applications/mochi-links.desktop -t $out/share/applications
    substituteInPlace $out/share/applications/mochi-links.desktop \
      --replace-fail /usr/bin/ $out/bin/
  ''
  + lib.optionalString (stdenv.buildPlatform.canExecute stdenv.hostPlatform) ''
    installShellCompletion --cmd mochi \
      --bash <($out/bin/mochi completions bash) \
      --fish <($out/bin/mochi completions fish) \
      --zsh <($out/bin/mochi completions zsh)
  ''
  + ''
    # xdg-desktop-portal-hyprland runs one program, without arguments of
    # our choosing, as its screen-share picker.
    makeWrapper $out/bin/mochi $out/bin/mochi-share-picker --add-flags share-pick
    # sudo -A and ssh run one program, their prompt its argument, to ask for
    # a password: SUDO_ASKPASS and SSH_ASKPASS.
    makeWrapper $out/bin/mochi $out/bin/mochi-askpass --add-flags askpass
    # `mochi plugins` clones, downloads and unpacks with these, after
    # whatever the user has.
    wrapProgram $out/bin/mochi \
      --suffix PATH : ${
        lib.makeBinPath [
          git
          curl
          gnutar
          gzip
          xz
        ]
      }
    wrapProgram $out/bin/mochid \
      --suffix PATH : ${lib.makeBinPath [ curl ]} \
      --set-default MOCHI_FONTS $out/share/mochi/fonts \
      --set-default MOCHI_LAVAPIPE_ICD ${lavapipe} \
      ${lib.optionalString withGpuScreenRecorder "--suffix PATH : ${
        lib.makeBinPath [ gpu-screen-recorder ]
      }"}
  '';

  # The dlopen libraries go into the RUNPATH, not a wrapper's
  # LD_LIBRARY_PATH: the lock starts the lock face with a cleared
  # environment, and the programs mochi-ui opens shouldn't inherit them.
  # Every binary gets them: built together with mochi-ui, cargo turns on
  # gpui's `wayland-backend/dlopen` for all, so mochid's and mochi-lock's
  # Wayland clients load libwayland-client too. After the fixup, which
  # drops RUNPATH entries no library links to.
  postFixup = ''
    for binary in mochi-ui mochi-lock .mochid-wrapped .mochi-wrapped; do
      patchelf --add-rpath ${lib.makeLibraryPath uiLibraries} $out/bin/$binary
    done
  '';

  meta = {
    description = "A desktop shell built around a central island";
    license = lib.licenses.mit;
    mainProgram = "mochid";
    platforms = lib.platforms.linux;
  };
}
