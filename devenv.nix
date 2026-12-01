{pkgs, ...}: {
  packages = [pkgs.just pkgs.mdbook];

  languages = {
    rust = {
      enable = true;
      channel = "stable";
    };
  };
}
