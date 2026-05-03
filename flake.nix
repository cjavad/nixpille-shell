{
  description = "nixpille — unified shell for the nixpille NixOS system";

  nixConfig = {
    extra-substituters = [ "https://nixpille-cache.javad.sh" ];
    extra-trusted-public-keys = [
      "nixpille-cache:c4ZIp0QgXsbZ+Kz/6oKBgP9+04P9oUDPdXEckjnhmJA="
    ];
  };

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = { self, nixpkgs, flake-utils, ... }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        pkgs = nixpkgs.legacyPackages.${system};
        llvm = pkgs.llvmPackages_latest;

        nativeBuildInputs = with pkgs; [
          pkg-config
          llvm.clang
          llvm.libclang
          makeWrapper
          rustPlatform.bindgenHook
        ];

        buildInputs = with pkgs; [
          libfprint
          glib
          glib.dev

          udev
          gtk4
          gtk4-layer-shell
          librsvg
          libxkbcommon
          pam
          pixman
          nss

          # GTK4 transitives that rustc's output binary dlopens at runtime;
          # keeping them here so LD_LIBRARY_PATH resolves them both in the
          # dev shell and in the wrapped binary.
          pango
          cairo
          gdk-pixbuf
          graphene
          fontconfig
          freetype
          harfbuzz
          dbus
        ];

        # Drop dev-only artefacts (.direnv, target/, .git) that would otherwise
        # dangle into the store path.
        cleanRepo = src: pkgs.lib.cleanSourceWith {
          inherit src;
          filter = path: type:
            let base = baseNameOf (toString path); in
            !(builtins.elem base [
              ".direnv" "target" ".git" "result" ".idea"
            ]);
        };

        nixpille = pkgs.rustPlatform.buildRustPackage {
          pname = "nixpille";
          version = "0.2.0";

          src = cleanRepo self;

          cargoLock = {
            lockFile = ./Cargo.lock;
            outputHashes = {
              "ori-0.1.0" = "sha256-+Q4plQ7RobXtsOlYWmfJxCsx8hcIFvyFz5Xtx9e8Rw4=";
              "ori-native-0.1.0" = "sha256-xsdSQsz9ImKSSw99ElRhR7pLC9jCAzBoudcZFOwQ9Xc=";
            };
          };

          inherit nativeBuildInputs buildInputs;

          LIBCLANG_PATH = "${llvm.libclang.lib}/lib";
          # bindgen build-scripts (pam-sys) dlopen libclang at run.
          preBuild = ''
            export LD_LIBRARY_PATH="${llvm.libclang.lib}/lib''${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
          '';

          # Tests need a Hyprland session, X server, etc. — skip in the build sandbox.
          doCheck = false;

          # Wrap so the final binary can dlopen GTK + friends at run.
          postFixup = ''
            wrapProgram $out/bin/nixpille \
              --prefix LD_LIBRARY_PATH : ${pkgs.lib.makeLibraryPath buildInputs}
          '';

          meta = with pkgs.lib; {
            description = "Unified shell for the nixpille NixOS system";
            mainProgram = "nixpille";
            license = licenses.mit;
            platforms = platforms.linux;
          };
        };
      in
      {
        packages.default = nixpille;
        packages.nixpille = nixpille;

        devShells.default = pkgs.mkShell {
          inherit nativeBuildInputs buildInputs;

          LIBCLANG_PATH = "${llvm.libclang.lib}/lib";
          MESA_LOG_LEVEL = "error";
          LD_LIBRARY_PATH = "${llvm.libclang.lib}/lib:${pkgs.lib.makeLibraryPath buildInputs}";
        };
      }
    );
}
