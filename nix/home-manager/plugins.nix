{
  lib,
  ...
}:
{
  options.programs.modorganizer2.settings = lib.mkOption {
    type = lib.types.submodule {
      options.plugins = lib.mkOption {
        type = lib.types.attrsOf (
          lib.types.submodule {
            options = {
              tree = lib.mkOption {
                type = lib.types.path;
                example = lib.literalExpression "./mo2-plugins/notes";
                description = "The plugin's files, copied into each instance's plugins directory.";
              };

              seeds = {
                prefix = lib.mkOption {
                  type = lib.types.attrsOf lib.types.path;
                  default = { };
                  example = lib.literalExpression ''{ "users/steamuser/AppData/Local/ModOrganizer/notes.ini" = ./notes.ini; }'';
                  description = "Files copied into the Proton prefix of each instance that lists this plugin when nothing is at their path yet, keyed by that path under drive_c.";
                };

                profile = lib.mkOption {
                  type = lib.types.attrsOf lib.types.path;
                  default = { };
                  example = lib.literalExpression ''{ "notes_style.css" = ./notes_style.css; }'';
                  description = "Files copied for every Mod Organizer profile in each instance that lists this plugin when nothing is at their path yet, keyed by that path in the profile.";
                };
              };
            };
          }
        );
        default = { };
        description = "Mod Organizer plugins installed into the instances that list them, keyed by name.";
      };
    };
  };
}
