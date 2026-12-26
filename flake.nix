{
  description = "Curiosa: development shell";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { nixpkgs, rust-overlay, ... }:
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

      # Only `waylandsink` with its library, because all of gst-plugins-bad takes long to build.
      waylandsink = pkgs.stdenv.mkDerivation {
        pname = "gst-waylandsink";
        inherit (pkgs.gst_all_1.gst-plugins-bad) version src;
        patches = [ ./nix/waylandsink-race.patch ./nix/waylandsink-clip.patch ];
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
        mesonFlags = [ "-Dwayland=enabled" ];
      };

      mkDevShell = extraPackages: pkgs.mkShell {
        packages = [
          rust
          pkgs.pkg-config
          pkgs.weston # The compositor that the tests run in, without a screen.
          pkgs.niri # Another one, which treats subsurfaces differently.
          pkgs.wlrctl # Moves and clicks the mouse in tests.
          pkgs.wtype # Types in tests.
          pkgs.gst_all_1.gstreamer.bin # gst-launch-1.0 and gst-inspect-1.0.
          pkgs.cmake # Builds BoringSSL, for `wreq`.
          pkgs.rustPlatform.bindgenHook # The same.
        ] ++ extraPackages;

        # GStreamer's setup hook also puts the plugins of these where GStreamer looks for them.
        buildInputs = [
          waylandsink # Before gst-plugins-bad, which has it too.
          pkgs.gst_all_1.gstreamer
          pkgs.gst_all_1.gst-plugins-base
          pkgs.gst_all_1.gst-plugins-good # MP4 and HTTP.
          pkgs.gst_all_1.gst-plugins-bad # waylandsink, HLS and hardware decoding.
          pkgs.gst_all_1.gst-libav # Software decoding.
          pkgs.wayland
          pkgs.libxkbcommon
        ];

        # Makes plugins components. It comes with Rust, but not in PATH.
        CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_LINKER =
          "${rust}/lib/rustlib/x86_64-unknown-linux-gnu/bin/wasm-component-ld";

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
    in
    {
      devShells.${system} = {
        default = mkDevShell [ pkgs.claude-code ];
        # Without the tools that only people need.
        ci = mkDevShell [ ];
      };
    };
}
