{
  lib,
  ...
}:
{
  options.programs.modorganizer2.settings = lib.mkOption {
    type = lib.types.submodule {
      options.instances = lib.mkOption {
        type = lib.types.attrsOf (
          lib.types.submodule {
            options = {
              enable = lib.mkOption {
                type = lib.types.bool;
                default = false;
                description = "Whether `mo2 sync` installs this instance. Disabling it makes `mo2 sync` delete everything it can recreate, keeping mods, downloads, overwrite, profiles and ModOrganizer.ini.";
              };

              game_name = lib.mkOption {
                type = lib.types.str;
                description = "Mod Organizer's own name for the game.";
              };

              dir = lib.mkOption {
                type = lib.types.str;
                description = "The directory this instance's Mod Organizer is installed into.";
              };

              app_id = lib.mkOption {
                type = lib.types.ints.u32;
                description = "The game's Steam app id.";
              };

              tricks = lib.mkOption {
                type = lib.types.listOf lib.types.str;
                default = [ ];
                description = "winetricks verbs installed into this game's Proton prefix.";
              };

              plugins = lib.mkOption {
                type = lib.types.listOf lib.types.str;
                default = [ ];
                description = "Names of the plugins installed into this instance.";
              };

              executables = lib.mkOption {
                type = lib.types.listOf lib.types.str;
                default = [ ];
                description = "Titles of the executables added to this instance's run menu.";
              };

              seeds = {
                prefix = lib.mkOption {
                  type = lib.types.attrsOf lib.types.path;
                  default = { };
                  description = "Files copied into this game's Proton prefix when nothing is at their path yet, keyed by that path under drive_c.";
                };

                profile = lib.mkOption {
                  type = lib.types.attrsOf lib.types.path;
                  default = { };
                  description = "Files copied for every Mod Organizer profile in this instance when nothing is at their path yet, keyed by that path in the profile.";
                };
              };
            };
          }
        );
        default = { };
        description = "Mod Organizer instances, keyed by the game's Nexus domain.";
      };
    };
  };
}
