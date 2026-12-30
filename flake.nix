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

      # Only for the Android shells, so that nobody accepts Google's license who doesn't use them:
      # https://developer.android.com/studio/terms
      androidPkgs = import nixpkgs {
        inherit system;
        config = {
          android_sdk.accept_license = true;
          allowUnfreePredicate = pkg: builtins.elem (nixpkgs.lib.getName pkg) [
            # The SDK parts, each with the archive it is unpacked from.
            "android-sdk-build-tools" "build-tools"
            "android-sdk-cmdline-tools" "cmdline-tools"
            "android-sdk-ndk" "ndk"
            "android-sdk-platform-tools" "platform-tools"
            "android-sdk-platforms" "platforms"
            "android-sdk-tools" "tools"
            # Only in the emulator shell.
            "android-sdk-emulator" "emulator"
            "android-sdk-system-image-${emulatorPlatform}-default-x86_64"
            "system-image-${emulatorPlatform}-default-x86_64"
            "android-sdk-system-image-${oldestPlatform}-default-x86_64"
            "system-image-${oldestPlatform}-default-x86_64"
          ];
        };
      };

      # Keep compileSdk, buildToolsVersion and ndkVersion in android/app/build.gradle.kts equal to these.
      platform = "37.2";
      buildTools = "37.0.0";
      ndk = "30.0.16248370";
      # The Android version in the emulator: the newest one with an image without Google's apps.
      emulatorPlatform = "37.0";
      # The oldest one that the app runs on: minSdk in android/app/build.gradle.kts.
      oldestPlatform = "34";

      sdkParts = {
        platformVersions = [ platform ];
        buildToolsVersions = [ buildTools ];
        includeNDK = true;
        ndkVersions = [ ndk ];
        includeCmake = false;
        includeEmulator = false;
      };

      # For `android/test.sh`. Several GB more than the shell for building.
      mkEmulatorShell = version: mkAndroidShell {
        sdkParts = sdkParts // {
          platformVersions = [ platform version ];
          includeEmulator = true;
          includeSystemImages = true;
          systemImageTypes = [ "default" ];
          abiVersions = [ "x86_64" ];
        };
        targets = [ "aarch64-linux-android" "x86_64-linux-android" ];
        env.CURIOSA_SYSTEM_IMAGE = "system-images;android-${version};default;x86_64";
      };

      # Like the shells of Obelus. `android/build.sh` uses them.
      mkAndroidShell = { sdkParts, targets, env ? { } }:
        let
          android = androidPkgs.androidenv.composeAndroidPackages sdkParts;
          sdk = "${android.androidsdk}/libexec/android-sdk";
          toolchain = rust.override {
            targets = [ "wasm32-unknown-unknown" ] ++ targets;
          };
          jdk = pkgs.jdk21;
        in
        pkgs.mkShell {
          packages = [
            toolchain
            android.androidsdk
            jdk
            pkgs.cargo-about # For licenses.sh, together with jq.
            pkgs.jq
            pkgs.cmake # Builds BoringSSL, for `wreq`, and Git patches it.
            pkgs.ffmpeg-headless # Makes the test videos.
            pkgs.git
            pkgs.gradle_9
            pkgs.rustPlatform.bindgenHook # For BoringSSL.
          ];
          env = wasmLinker // {
            CURIOSA_ANDROID_SHELL = "1";
            ANDROID_HOME = sdk;
            ANDROID_NDK_ROOT = "${sdk}/ndk/${ndk}";
            # Older names for the same two, which could otherwise point to another copy on this machine.
            ANDROID_SDK_ROOT = sdk;
            ANDROID_NDK_HOME = "${sdk}/ndk/${ndk}";
            JAVA_HOME = jdk.home;
            # The aapt2 that Gradle downloads does not run under Nix, so use the SDK's.
            GRADLE_OPTS = "-Dorg.gradle.project.android.aapt2FromMavenOverride=${sdk}/build-tools/${buildTools}/aapt2";
          } // env;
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
          ./nix/tsdemux-section.patch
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
        patches = pkgs.gst_all_1.gst-plugins-good.patches ++ [
          ./nix/hls-start-race.patch
          ./nix/hls-transfer-error.patch
        ];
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
          pkgs.cargo-about # For licenses.sh, together with jq.
          pkgs.cargo-deny # Looks for problems of the dependencies.
          pkgs.jq
          pkgs.pkg-config
          pkgs.weston # The compositor that the tests run in, without a screen.
          pkgs.niri # Another one, which treats subsurfaces differently.
          pkgs.wlrctl # Moves and clicks the mouse in tests.
          pkgs.wtype # Types in tests.
          pkgs.dbus # Its daemon brings the dialogs for files to the app in tests.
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
        inherit ((nixpkgs.lib.importTOML ./Cargo.toml).workspace.package) version;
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
          "--locked --target wasm32-unknown-unknown -p plugin-lewdex -p plugin-pornhub -p plugin-redgifs -p plugin-xhamster -p plugin-xvideos";
        installPhaseCommand = ''
          mkdir $out
          cp target/wasm32-unknown-unknown/plugin/{lewdex,pornhub,redgifs,xhamster,xvideos}.wasm $out
        '';
      });

      # The licenses of what is inside the app. Only made again when Cargo.lock, a Cargo.toml or these files change.
      licenses = craneLib.mkCargoDerivation (source // {
        pname = "curiosa-licenses";
        src = craneLib.mkDummySrc {
          inherit (source) src;
          extraDummyScript = ''
            cp ${./licenses.sh} $out/licenses.sh
            cp ${./deny.toml} $out/deny.toml
            mkdir -p $out/flatpak $out/crates/curiosa/{fonts,icons}
            cp ${./flatpak/LGPL-2.1.txt} $out/flatpak/LGPL-2.1.txt
            cp ${./crates/curiosa/fonts/OFL.txt} $out/crates/curiosa/fonts/OFL.txt
            cp ${./crates/curiosa/fonts/OFL-Alegreya.txt} $out/crates/curiosa/fonts/OFL-Alegreya.txt
            cp ${./crates/curiosa/icons/LICENSE} $out/crates/curiosa/icons/LICENSE
            # Crane leaves this out, but cargo-about only skips our own crates because of it.
            sed -i 's/^\[package\]$/&\npublish = false/' $out/crates/*/Cargo.toml $out/plugins/*/Cargo.toml
          '';
        };
        cargoArtifacts = null;
        nativeBuildInputs = [ pkgs.cargo-about pkgs.jq ];
        buildPhaseCargoCommand = "bash ./licenses.sh linux licenses.json";
        installPhaseCommand = "cp licenses.json $out";
        doInstallCargoArtifacts = false;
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

      # Makes the key for releases of the Android app. The owner runs it once.
      makeReleaseKey = pkgs.writeShellApplication {
        name = "make-release-key";
        runtimeInputs = [ pkgs.gh pkgs.jdk21_headless ];
        text = builtins.readFile ./release/make-key.sh;
      };

      # Makes the key for the Flatpak's updates. The owner runs it once.
      makeFlatpakKey = pkgs.writeShellApplication {
        name = "make-flatpak-key";
        runtimeInputs = [ pkgs.gawk pkgs.gh pkgs.gnupg ];
        text = builtins.readFile ./release/make-flatpak-key.sh;
      };

      # Lets GitHub sign our plugins. The owner runs it once.
      sharePluginKey = pkgs.writeShellApplication {
        name = "share-plugin-key";
        runtimeInputs = [ pkgs.gh pkgs.minisign pkgs.openssh ];
        runtimeEnv.CURIOSA_REPO_RS = ./crates/curiosa-core/src/repo.rs; # Has the public key.
        text = builtins.readFile ./release/share-plugin-key.sh;
      };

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
        # Iced loads these while it runs, so the linker does not record where they are. `rfd` does the same
        # with D-Bus, and without it no dialog for files opens.
        LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath [
          pkgs.dbus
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
        "--set" "CURIOSA_LICENSES" "${licenses}"
        "--set" "GST_PLUGIN_SYSTEM_PATH_1_0" (pkgs.lib.makeSearchPath "lib/gstreamer-1.0" (map pkgs.lib.getLib gstreamer))
        # Apart from the system's GStreamer, which has other plugins.
        "--run" "export GST_REGISTRY=\"\${XDG_CACHE_HOME:-$HOME/.cache}/curiosa/gstreamer.bin\""
      ] ++ pkgs.lib.concatLists (pkgs.lib.mapAttrsToList (name: value: [ "--set" name value ]) environment);
    in
    {
      packages.${system} = { default = curiosa; inherit curiosa plugins publish; make-release-key = makeReleaseKey; make-flatpak-key = makeFlatpakKey; share-plugin-key = sharePluginKey; };

      devShells.${system} = {
        # Two coding agents, and what they read the issues with.
        default = mkDevShell [ pkgs.claude-code pkgs.codex pkgs.gh ];
        # Without the tools that only people need.
        ci = mkDevShell [ ];
        # For `android/build.sh`. Several GB, so it is separate.
        android = mkAndroidShell {
          inherit sdkParts;
          targets = [ "aarch64-linux-android" ];
        };
        emulator = mkEmulatorShell emulatorPlatform;
        emulator-oldest = mkEmulatorShell oldestPlatform;
      };
    };
}
