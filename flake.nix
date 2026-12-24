{
  description = "A fast, output-compatible Rust reimplementation of the AWS CLI v2";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    crane.url = "github:ipetkov/crane";
    flake-parts.url = "github:hercules-ci/flake-parts";
    treefmt-nix.url = "github:numtide/treefmt-nix";
  };

  outputs =
    inputs@{ flake-parts, ... }:
    flake-parts.lib.mkFlake { inherit inputs; } {
      systems = [
        "x86_64-linux"
        "aarch64-darwin"
      ];

      imports = [ inputs.treefmt-nix.flakeModule ];

      perSystem =
        { pkgs, lib, ... }:
        let
          awscliReferenceSrc = pkgs.fetchFromGitHub {
            owner = "aws";
            repo = "aws-cli";
            rev = "2.44.7";
            hash = "sha256-jz7gZR0/+yqe4/rEewapJZj6yu3aDpg8j6v1pjmm0a4=";
          };
          awscliReference = pkgs.stdenv.mkDerivation rec {
            pname = "awscli-reference";
            version = "2.44.7";
            src = pkgs.fetchurl {
              url = "https://awscli.amazonaws.com/awscli-exe-linux-x86_64-${version}.zip";
              hash = "sha256-gU/0sya3eDKSQILOWyOlYnldVpctuXem/gpk/2g8cSk=";
            };
            nativeBuildInputs = [ pkgs.unzip ];
            unpackPhase = "unzip -q $src";
            installPhase = ''
              mkdir -p $out/lib $out/bin
              cp -r aws/dist $out/lib/aws-cli
              cat > $out/bin/aws <<SH
              #!${pkgs.runtimeShell}
              export LD_LIBRARY_PATH=$out/lib/aws-cli:${
                lib.makeLibraryPath [
                  pkgs.zlib
                  pkgs.stdenv.cc.cc.lib
                ]
              }
              exec ${pkgs.stdenv.cc.libc}/lib/ld-linux-x86-64.so.2 $out/lib/aws-cli/aws "\$@"
              SH
              chmod +x $out/bin/aws
            '';
            meta.platforms = [ "x86_64-linux" ];
          };
          craneLib = inputs.crane.mkLib pkgs;
          manifests = [
            ./Cargo.toml
            ./difftest/Cargo.toml
            ./helpgen/Cargo.toml
            ./models/Cargo.toml
            ./models/services-a-l/Cargo.toml
            ./models/services-m-z/Cargo.toml
          ];
          source =
            files:
            lib.fileset.toSource {
              root = ./.;
              fileset = lib.fileset.unions files;
            };
          awsrFiles = manifests ++ [
            ./Cargo.lock
            ./build.rs
            ./models
            (lib.fileset.fileFilter (
              file:
              lib.any file.hasExt [
                "html"
                "json"
                "rs"
              ]
            ) ./src)
          ];
          commonArgs = {
            strictDeps = true;
            doCheck = false;
            cargoVendorDir = craneLib.vendorCargoDeps { cargoLock = ./Cargo.lock; };
            env = {
              CARGO_BUILD_TARGET = pkgs.stdenv.hostPlatform.rust.rustcTarget;
            }
            // lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
              RUSTFLAGS = "-C target-feature=+crt-static -L native=${pkgs.glibc.static}/lib";
            };
          };
          # The compiled dependencies. The versions of the workspace crates are
          # left out of the manifests and the lock file, so a release or a new
          # reference version reuses them.
          cargoArtifacts =
            let
              lock = lib.importTOML ./Cargo.lock;
              isWorkspaceCrate = package: !(package ? source);
              workspaceCrates = map (package: package.name) (lib.filter isWorkspaceCrate lock.package);
              isWorkspaceVersion =
                path:
                lib.last path == "version"
                && (
                  path == [
                    "package"
                    "version"
                  ]
                  || lib.elem (lib.last (lib.init path)) workspaceCrates
                );
            in
            craneLib.buildDepsOnly (
              commonArgs
              // {
                pname = "awsr";
                version = "0.0.0";
                dummySrc = craneLib.mkDummySrc {
                  src = source (manifests ++ [ (lib.fileset.fileFilter (file: file.hasExt "rs") ./.) ]);
                  cargoLock = craneLib.writeTOML "Cargo.lock" (
                    lock
                    // {
                      package = map (
                        package: package // lib.optionalAttrs (isWorkspaceCrate package) { version = "0.0.0"; }
                      ) lock.package;
                    }
                  );
                  cleanCargoTomlFilter = path: craneLib.filters.cargoTomlDefault path && !(isWorkspaceVersion path);
                };
                buildPhaseCargoCommand = "cargoWithProfile build --locked -p awsr";
              }
            );
          helpgen = craneLib.buildPackage (
            commonArgs
            // {
              inherit cargoArtifacts;
              inherit (craneLib.crateNameFromCargoToml { cargoToml = ./helpgen/Cargo.toml; }) pname version;
              src = source (awsrFiles ++ [ ./helpgen/src ]);
              cargoExtraArgs = "--locked -p awsr-helpgen";
            }
          );
          helpPages = pkgs.runCommand "awsr-help-pages.bin" { nativeBuildInputs = [ pkgs.groff ]; } ''
            HOME=$TMPDIR ${helpgen}/bin/awsr-helpgen $out
          '';
          awsrWithoutHelpPages = craneLib.buildPackage (
            commonArgs
            // {
              inherit cargoArtifacts;
              inherit (craneLib.crateNameFromCargoToml { cargoToml = ./Cargo.toml; }) pname version;
              src = source awsrFiles;
              cargoExtraArgs = "--locked -p awsr";
              meta = {
                description = "A fast, output-compatible Rust reimplementation of the AWS CLI v2";
                homepage = "https://github.com/conao3/rust-awscli";
                license = lib.licenses.asl20;
                mainProgram = "awsr";
                platforms = lib.platforms.unix;
              };
            }
          );
        in
        {
          packages = {
            default = awsrWithoutHelpPages.overrideAttrs { AWSR_HELP_PAGES = helpPages; };
            awsr-without-help-pages = awsrWithoutHelpPages;
          }
          // lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux { awscli-reference = awscliReference; };

          devShells.default = pkgs.mkShell {
            packages =
              with pkgs;
              [
                cargo
                clippy
                gnumake
                groff
                rust-analyzer
                rustc
                rustfmt
                zstd
                jq
                hyperfine
                (python3.withPackages (
                  ps: with ps; [
                    awscrt
                    colorama
                    cryptography
                    distro
                    docutils
                    jmespath
                    prompt-toolkit
                    python-dateutil
                    ruamel-yaml
                    urllib3
                  ]
                ))
              ]
              ++ lib.optional stdenv.hostPlatform.isLinux awscliReference;
            AWSR_REFERENCE_SRC = "${awscliReferenceSrc}";
            AWSR_REFERENCE_AWS = lib.optionalString pkgs.stdenv.hostPlatform.isLinux "${awscliReference}/bin/aws";
          };

          treefmt.programs = {
            nixfmt.enable = true;
            rustfmt.enable = true;
          };
        };
    };
}
