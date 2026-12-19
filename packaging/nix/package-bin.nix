# Mochi from its latest GitHub release, already built: nothing compiles.
# `release.json`, which the release workflow writes after publishing,
# names the archive for each system and its hash. The binaries are patched
# to find this system's libraries, and wrapped like the built package.
{
  lib,
  stdenv,
  fetchurl,
  autoPatchelfHook,
  makeWrapper,
  libpulseaudio,
  linux-pam,
  libxkbcommon,
  wayland,
  vulkan-loader,
  libGL,
  mesa,
  fontconfig,
  freetype,
  git,
  curl,
  gnutar,
  gzip,
  xz,
  gpu-screen-recorder,
  withGpuScreenRecorder ? true,
}:

let
  release = lib.importJSON ./release.json;
  asset =
    release.assets.${stdenv.hostPlatform.system}
      or (throw "Mochi publishes no release for ${stdenv.hostPlatform.system}");
  # As package.nix: what mochi-ui loads with dlopen, and lavapipe for the
  # lock face.
  uiLibraries = [
    wayland
    vulkan-loader
    libGL
    libxkbcommon
    fontconfig
    freetype
  ];
  lavapipe = "${mesa}/share/vulkan/icd.d/lvp_icd.${stdenv.hostPlatform.uname.processor}.json";
in
stdenv.mkDerivation {
  pname = "mochi-bin";
  inherit (release) version;

  src = fetchurl { inherit (asset) url sha256; };

  nativeBuildInputs = [
    autoPatchelfHook
    makeWrapper
  ];
  # libpulse for the OSD module; PAM and xkbcommon for the lock screen; the
  # rest for mochi-ui.
  buildInputs = [
    libpulseaudio
    linux-pam
    stdenv.cc.cc.lib
  ]
  ++ uiLibraries;

  dontBuild = true;

  installPhase = ''
    runHook preInstall
    mkdir -p $out
    cp -r bin share lib $out/
    substituteInPlace $out/lib/systemd/user/mochid.service \
      $out/share/applications/mochi-links.desktop \
      --replace-fail /usr/bin/ $out/bin/
    runHook postInstall
  '';

  # As the built package: the share picker xdg-desktop-portal-hyprland runs,
  # the tools `mochi plugins` uses, the fonts and lavapipe for mochid, and
  # the dlopen libraries in the RUNPATH.
  # A release from before mochi-ui (0.4.8 and older) needs Quickshell,
  # which this flake no longer has: the build stops and says so.
  postFixup = ''
    if [ ! -e $out/bin/mochi-ui ]; then
      echo "Mochi ${release.version} predates mochi-ui and needs Quickshell;" \
        "use packages.mochi, or a release from after 0.4.8" >&2
      exit 1
    fi
    # All of them: built with mochi-ui, their Wayland clients load
    # libwayland-client with dlopen, as package.nix says.
    for binary in mochi-ui mochi-lock mochid mochi; do
      patchelf --add-rpath ${lib.makeLibraryPath uiLibraries} $out/bin/$binary
    done
    makeWrapper $out/bin/mochi $out/bin/mochi-share-picker --add-flags share-pick
    # sudo -A and ssh run one program, their prompt its argument, to ask for
    # a password: SUDO_ASKPASS and SSH_ASKPASS.
    makeWrapper $out/bin/mochi $out/bin/mochi-askpass --add-flags askpass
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

  meta = {
    description = "A desktop shell built around a central island, from its release";
    homepage = "https://github.com/DavidutzDev/mochi";
    license = lib.licenses.mit;
    mainProgram = "mochid";
    platforms = builtins.attrNames release.assets;
    sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
  };
}
