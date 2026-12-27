{
  description = "Curiosa";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    crane.url = "github:ipetkov/crane/v0.24.0";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { nixpkgs, crane, rust-overlay, ... }:
    let
      system = "x86_64-linux";

      pkgs = import nixpkgs {
        inherit system;
        overlays = [ rust-overlay.overlays.default ];
        # Everything unfree in the shell, by name. Anything else is refused.
        config.allowUnfreePredicate = pkg: builtins.elem (nixpkgs.lib.getName pkg) [
          "claude-code"
        ];
      };

      rust = pkgs.rust-bin.stable.latest.default.override {
        extensions = [ "rust-src" "rust-analyzer" ];
        targets = [ "wasm32-unknown-unknown" ]; # For the plugins.
      };

      # Only the plugins that we patch, because all of gst-plugins-bad takes long to build.
      patched = pkgs.stdenv.mkDerivation {
        pname = "gst-curiosa";
        inherit (pkgs.gst_all_1.gst-plugins-bad) version src;
        patches = [
          ./nix/waylandsink-race.patch
          ./nix/waylandsink-clip.patch
          ./nix/tsdemux-continuity.patch
        ];
        nativeBuildInputs = [
          pkgs.meson
          pkgs.ninja
          pkgs.pkg-config
          pkgs.python3
          pkgs.wayland-scanner
        ];
        buildInputs = [
          pkgs.gst_all_1.gstreamer
          pkgs.gst_all_1.gst-plugins-base
          pkgs.libdrm
          pkgs.wayland
          pkgs.wayland-protocols
        ];
        postPatch = "patchShebangs .";
        mesonAutoFeatures = "disabled";
        mesonFlags = [ "-Dwayland=enabled" "-Dmpegtsdemux=enabled" ];
      };

      # The same for gst-plugins-good.
      patchedHls = pkgs.stdenv.mkDerivation {
        pname = "gst-curiosa-hls";
        inherit (pkgs.gst_all_1.gst-plugins-good) version src;
        patches = pkgs.gst_all_1.gst-plugins-good.patches ++ [ ./nix/hls-start-race.patch ];
        nativeBuildInputs = [ pkgs.meson pkgs.ninja pkgs.pkg-config pkgs.python3 ];
        buildInputs = [
          pkgs.gst_all_1.gstreamer
          pkgs.gst_all_1.gst-plugins-base
          pkgs.libGL # Meson wants this and the next three, but nothing here uses them.
          pkgs.libx11
          pkgs.libxcb
          pkgs.wayland
          pkgs.libsoup_3
          pkgs.libxml2
          pkgs.nettle
        ];
        postPatch = "patchShebangs .";
        mesonAutoFeatures = "disabled";
        mesonFlags = [ "-Dadaptivedemux2=enabled" "-Dhls-crypto=nettle" ];
      };

      mkDevShell = extraPackages: pkgs.mkShell {
        packages = [
          rust
          pkgs.pkg-config
          pkgs.weston # The compositor that the tests run in, without a screen.
          pkgs.niri # Another one, which treats subsurfaces differently.
          pkgs.wlrctl # Moves and clicks the mouse in tests.
          pkgs.wtype # Types in tests.
          pkgs.minisign # Signs plugins, also in tests.
          pkgs.gst_all_1.gstreamer.bin # gst-launch-1.0 and gst-inspect-1.0.
          pkgs.cmake # Builds BoringSSL, for `wreq`.
          pkgs.rustPlatform.bindgenHook # The same.
        ] ++ extraPackages;

        # GStreamer's setup hook also puts the plugins of these where GStreamer looks for them.
        buildInputs = gstreamer ++ [ pkgs.wayland pkgs.libxkbcommon ];
        env = environment // wasmLinker;
      };

      # Builds the dependencies apart from our own code, so that they are only compiled again when
      # Cargo.lock, a Cargo.toml or this flake changes.
      craneLib = (crane.mkLib pkgs).overrideToolchain rust;
      source = {
        version = "0.0.0";
        src = nixpkgs.lib.fileset.toSource {
          root = ./.;
          fileset = nixpkgs.lib.fileset.unions [ ./Cargo.toml ./Cargo.lock ./crates ./plugins ];
        };
        strictDeps = true;
        # CI runs the tests.
        doCheck = false;
        # Crane would run `cargo check` on the dependencies before it builds them. Nothing uses that.
        cargoCheckCommand = "true";
      };

      plugins = craneLib.buildPackage (source // {
        pname = "curiosa-plugins";
        env = wasmLinker;
        CARGO_PROFILE = "plugin";
        cargoExtraArgs =
          "--locked --target wasm32-unknown-unknown -p plugin-lewdex -p plugin-pornhub -p plugin-xhamster";
        installPhaseCommand = ''
          mkdir $out
          cp target/wasm32-unknown-unknown/plugin/{lewdex,pornhub,xhamster}.wasm $out
        '';
      });

      app = source // {
        pname = "curiosa";
        cargoExtraArgs = "--locked -p curiosa";
        nativeBuildInputs = [
          pkgs.cmake # Builds BoringSSL, for `wreq`, and Git patches it.
          pkgs.git
          pkgs.pkg-config
          pkgs.rustPlatform.bindgenHook
        ];
        # Not the plugins of GStreamer, or every patch to them compiles the dependencies again.
        buildInputs = [
          pkgs.gst_all_1.gstreamer
          pkgs.gst_all_1.gst-plugins-base
          pkgs.wayland
          pkgs.libxkbcommon
          pkgs.sqlite
          pkgs.zstd
        ];
        # Otherwise each step has its own seed, and bindgen and BoringSSL are compiled again.
        NIX_OUTPATH_USED_AS_RANDOM_SEED = "curiosaapp";
      };

      curiosa = craneLib.buildPackage (app // {
        # From `app`, because what follows contains the plugins, and changes with them.
        cargoArtifacts = craneLib.buildDepsOnly app;
        nativeBuildInputs = app.nativeBuildInputs ++ [ pkgs.makeWrapper ];
        postInstall = ''
          wrapProgram $out/bin/curiosa ${pkgs.lib.escapeShellArgs wrapperArguments}
        '';
        meta.mainProgram = "curiosa";
      });

      # Signs plugins and puts them into a plugin repo.
      publishCommand = app // {
        pname = "curiosa-publish";
        cargoExtraArgs = "--locked -p curiosa-publish";
        buildInputs = [ ]; # Without GStreamer and the rest that only the app needs.
      };
      publish = craneLib.buildPackage (publishCommand // {
        # Not the app's, because the shared libraries have other features there and compile again.
        cargoArtifacts = craneLib.buildDepsOnly publishCommand;
        nativeBuildInputs = app.nativeBuildInputs ++ [ pkgs.makeWrapper ];
        postInstall = ''
          wrapProgram $out/bin/curiosa-publish \
            --set-default CURIOSA_PLUGINS ${plugins} \
            --prefix PATH : ${pkgs.lib.makeBinPath [ pkgs.minisign ]}
        '';
        meta.mainProgram = "curiosa-publish";
      });

      # Makes plugins components. It comes with Rust, but not in PATH.
      wasmLinker.CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_LINKER =
        "${rust}/lib/rustlib/x86_64-unknown-linux-gnu/bin/wasm-component-ld";

      gstreamer = [
        # Before the others, which have the same plugins.
        patched
        patchedHls
        pkgs.gst_all_1.gstreamer
        pkgs.gst_all_1.gst-plugins-base
        pkgs.gst_all_1.gst-plugins-good # MP4 and HTTP.
        pkgs.gst_all_1.gst-plugins-bad # waylandsink, HLS and hardware decoding.
        pkgs.gst_all_1.gst-libav # Software decoding.
      ];

      # What the app needs while it runs.
      environment = {
        # Iced loads these while it runs, so the linker does not record where they are.
        LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath [
          pkgs.vulkan-loader
          pkgs.wayland
          pkgs.libxkbcommon
        ];
        # Nix programs only find graphics drivers by themselves on NixOS, so point to Mesa's.
        # Only those: another version from the system can crash.
        VK_DRIVER_FILES = "${pkgs.mesa}/share/vulkan/icd.d";
        # GStreamer's HTTP client loads its TLS support from here.
        GIO_EXTRA_MODULES = "${pkgs.glib-networking}/lib/gio/modules";
        LIBVA_DRIVERS_PATH = "${pkgs.mesa}/lib/dri";
        LIBGL_DRIVERS_PATH = "${pkgs.mesa}/lib/dri";
        GBM_BACKENDS_PATH = "${pkgs.mesa}/lib/gbm";
        __EGL_VENDOR_LIBRARY_DIRS = "${pkgs.mesa}/share/glvnd/egl_vendor.d";
      };

      wrapperArguments = [
        "--set" "CURIOSA_PLUGINS" "${plugins}"
        "--set" "GST_PLUGIN_SYSTEM_PATH_1_0" (pkgs.lib.makeSearchPath "lib/gstreamer-1.0" (map pkgs.lib.getLib gstreamer))
        # Apart from the system's GStreamer, which has other plugins.
        "--run" "export GST_REGISTRY=\"\${XDG_CACHE_HOME:-$HOME/.cache}/curiosa/gstreamer.bin\""
      ] ++ pkgs.lib.concatLists (pkgs.lib.mapAttrsToList (name: value: [ "--set" name value ]) environment);
    in
    {
      packages.${system} = { default = curiosa; inherit curiosa plugins publish; };

      devShells.${system} = {
        # Two coding agents, and what they read the issues with.
        default = mkDevShell [ pkgs.claude-code pkgs.codex pkgs.gh ];
        # Without the tools that only people need.
        ci = mkDevShell [ ];
      };
    };
}
