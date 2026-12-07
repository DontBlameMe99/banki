{
  description = "Banki development environment";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";

    # The bump workflow only touches Cargo.toml and Cargo.lock, so update this
    # pin by hand when the crate bumps: nix flake update noctalia-rs
    noctalia-rs = {
      url = "github:lumi673/noctalia-rs";
      flake = false;
    };
  };

  outputs = {nixpkgs, ...} @ inputs: let
    eachSystem = nixpkgs.lib.genAttrs ["x86_64-linux" "aarch64-linux"];

    pkgsFor = system: import nixpkgs {inherit system;};

    harnessFor = system: let
      pkgs = pkgsFor system;
      cargoToml = builtins.fromTOML (builtins.readFile (inputs.noctalia-rs + "/harness/Cargo.toml"));
    in
      pkgs.rustPlatform.buildRustPackage {
        pname = "noctalia-harness";
        version = cargoToml.package.version;
        src = inputs.noctalia-rs + "/harness";
        cargoLock.lockFile = inputs.noctalia-rs + "/harness/Cargo.lock";
        doCheck = false;
        strictDeps = true;
      };
  in {
    packages = eachSystem (system: {
      harness = harnessFor system;
    });

    devShells = eachSystem (system: let
      pkgs = pkgsFor system;
    in {
      default = pkgs.mkShell {
        packages = [
          pkgs.cargo
          pkgs.rustc
          pkgs.clippy
          pkgs.rustfmt
          pkgs.python3
          (harnessFor system)
        ];
      };
    });

    formatter = eachSystem (system: (pkgsFor system).alejandra);
  };
}
