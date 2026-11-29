{pkgs, ...}: {
  packages = [pkgs.mdbook];

  languages = {
    rust = {
      enable = true;
      channel = "stable";
    };
  };
}
