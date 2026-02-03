{
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = { nixpkgs, flake-utils, ... }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        pkgs = nixpkgs.legacyPackages.${system};
        
        # We define the LLVM packages specifically to ensure clang and libclang match
        llvm = pkgs.llvmPackages_latest;
      in
      {
        devShells.default = pkgs.mkShell rec {
          nativeBuildInputs = with pkgs; [
            pkg-config
            llvm.clang
            llvm.libclang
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
          ];

          LIBCLANG_PATH = "${llvm.libclang.lib}/lib";
          MESA_LOG_LEVEL = "error";
          LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath buildInputs;
        };
      }
    );
}
