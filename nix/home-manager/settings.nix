{
  config,
  pkgs,
  lib,
  ...
}:
let
  toml = pkgs.formats.toml { };
in
{
  options.programs.modorganizer2 = {
    enable = lib.mkEnableOption "Mod Organizer 2 instances managed by mo2";

    settings = lib.mkOption {
      type = lib.types.submodule { freeformType = toml.type; };
      default = { };
      description = "Written to {file}`$XDG_CONFIG_HOME/mo2rs/config.toml`.";
    };
  };

  config = lib.mkIf config.programs.modorganizer2.enable {
    xdg.configFile."mo2rs/config.toml".source = toml.generate "mo2rs-config.toml" (
      lib.filterAttrsRecursive (_: value: value != null) config.programs.modorganizer2.settings
    );
  };
}
