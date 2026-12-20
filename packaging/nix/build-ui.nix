# Builds mochi-ui with plugins' native view crates compiled in: what
# `mochi plugins install` does with cargo (crates/mochi-plugins/src/ui_host.rs),
# done by Nix for home-manager. The flake has it as
# `lib.buildUi pkgs { plugins = { pomodoro = <plugin dir>; }; }`.
#
# Each plugin is a directory as mochid reads it, like a `buildPlugin`
# output: its mochi-plugin.toml names its view crate in `[views] crate`.
# Plugins without one are left out; with none at all this returns null.
#
# The output has `mochi-ui` and `stamp.json`, which mochid reads through
# MOCHI_UI_HOST_DIR, and `bin/mochi-ui`. The stamp is written by
# `mochi plugins ui-stamp`, built from the same source, from the same crate
# directories mochid hashes, so it fits as long as plugins.toml points at
# these plugins.
#
# A view crate builds against the vendored crates of Mochi's Cargo.lock, so
# it can use what Mochi uses (serde, jiff, ...) and nothing else. It may take
# mochi-sdk from Mochi's git repository, which this points at the source
# here, or by a path relative to its place in the Mochi repository, like the
# examples: each crate sits four directories below the source's root.
{
  pkgs,
  # Mochi's source, with its Cargo.lock and vendor/.
  src,
}:

{
  # Plugin directories by id.
  plugins,
}:

let
  inherit (pkgs) lib;
  manifestOf = dir: builtins.fromTOML (builtins.readFile "${dir}/mochi-plugin.toml");
  crateOf = dir: (manifestOf dir).views.crate or null;
  natives = lib.filterAttrs (_: dir: crateOf dir != null) plugins;
  ids = lib.attrNames natives;
  version = (lib.importTOML "${src}/Cargo.toml").workspace.package.version;

  # Where a crate goes in the build tree, four levels down like
  # examples/plugins/<id>/ui in the repository.
  place = id: "plugins/native/${id}/${baseNameOf (crateOf natives.${id})}";
  rustName = id: "plugin_${lib.replaceStrings [ "-" ] [ "_" ] id}";
  packageName = id: (lib.importTOML "${natives.${id}}/${crateOf natives.${id}}/Cargo.toml").package.name;

  cargoToml = ''
    [package]
    name = "mochi-ui-host"
    version = "${version}"
    edition = "2024"
    publish = false

    [[bin]]
    name = "mochi-ui"
    path = "src/main.rs"

    [workspace]

    [dependencies]
    mochi-ui = { path = "../crates/mochi-ui" }
    ${lib.concatMapStrings (id: ''
      ${rustName id} = { package = "${packageName id}", path = "../${place id}" }
    '') ids}
    [patch.crates-io]
    gpui = { path = "../vendor/gpui" }
    gpui-macros = { path = "../vendor/gpui-macros" }
    gpui_platform_linux = { path = "../vendor/gpui_platform_linux" }
    gpui_renderer_wgpu = { path = "../vendor/gpui_renderer_wgpu" }

    [patch."https://github.com/DavidutzDev/mochi"]
    mochi-ui = { path = "../crates/mochi-ui" }
    mochi-ui-kit = { path = "../crates/mochi-ui-kit" }
    mochi-sdk = { path = "../crates/mochi-sdk" }
    mochi-protocol = { path = "../crates/mochi-protocol" }
  '';

  mainRs = ''
    fn main() -> std::process::ExitCode {
        mochi_ui::run(|reg| {
    ${lib.concatMapStrings (id: "        ${rustName id}::register(reg);\n") ids}    })
    }
  '';

  # wgpu and the Wayland client load these with dlopen.
  runtimeLibraries = with pkgs; [
    wayland
    vulkan-loader
    libxkbcommon
    fontconfig
    freetype
  ];
in
if ids == [ ] then
  null
else
  pkgs.rustPlatform.buildRustPackage {
    pname = "mochi-ui-host";
    inherit version src;

    cargoLock = {
      lockFile = "${src}/Cargo.lock";
      allowBuiltinFetchGit = true;
    };

    nativeBuildInputs = [
      pkgs.pkg-config
      pkgs.makeWrapper
    ];
    buildInputs = runtimeLibraries;

    postPatch = ''
      mkdir -p ui-host/src
      ${lib.concatMapStrings (id: ''
        mkdir -p "$(dirname ${place id})"
        cp -r --no-preserve=mode ${natives.${id}}/${crateOf natives.${id}} ${place id}
        rm -rf ${place id}/target
      '') ids}
      cp ${pkgs.writeText "Cargo.toml" cargoToml} ui-host/Cargo.toml
      cp ${pkgs.writeText "main.rs" mainRs} ui-host/src/main.rs
      # Mochi's lock pins what it was tested with; cargo adds the host and
      # the plugins' crates, from the vendored sources only.
      cp Cargo.lock ui-host/Cargo.lock
    '';

    buildPhase = ''
      runHook preBuild
      cargo build --offline --release --manifest-path ui-host/Cargo.toml --target-dir target
      runHook postBuild
    '';

    doCheck = false;

    installPhase = ''
      runHook preInstall
      install -Dm755 target/release/mochi-ui $out/mochi-ui
      wrapProgram $out/mochi-ui --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath runtimeLibraries}
      mkdir -p $out/bin
      ln -s ../mochi-ui $out/bin/mochi-ui
      cargo run --offline -p mochi --target-dir target -- plugins ui-stamp ${
        lib.concatMapStringsSep " " (id: "${id}=${natives.${id}}/${crateOf natives.${id}}") ids
      } > $out/stamp.json
      runHook postInstall
    '';

    meta = {
      description = "mochi-ui with the native views of ${lib.concatStringsSep ", " ids}";
      license = lib.licenses.mit;
      mainProgram = "mochi-ui";
      platforms = lib.platforms.linux;
    };
  }
