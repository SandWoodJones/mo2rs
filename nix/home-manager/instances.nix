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
              app_id = lib.mkOption {
                type = lib.types.ints.u32;
                description = "The game's Steam app id.";
              };

              dir = lib.mkOption {
                type = lib.types.str;
                description = "Where this instance's Mod Organizer install lives.";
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
