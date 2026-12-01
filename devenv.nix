{pkgs, ...}: {
  packages = [
    pkgs.hyperfine
    pkgs.just
    pkgs.lua5_5
    pkgs.mdbook
  ];

  languages = {
    rust = {
      enable = true;
      channel = "stable";
    };
  };
}
