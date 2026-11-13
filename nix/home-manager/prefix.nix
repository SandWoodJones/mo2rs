{
  lib,
  ...
}:
{
  options.programs.modorganizer2.settings = lib.mkOption {
    type = lib.types.submodule {
      options.prefix.fonts = lib.mkOption {
        type = lib.types.listOf (
          lib.types.submodule {
            options = {
              file = lib.mkOption {
                type = lib.types.path;
                description = "The font file, linked into the prefix's Windows fonts directory.";
              };

              family = lib.mkOption {
                type = lib.types.str;
                description = "The family name the font reports to Windows.";
              };

              replaces = lib.mkOption {
                type = lib.types.listOf lib.types.str;
                default = [ ];
                description = "Font families Wine should resolve to this one.";
              };
            };
          }
        );
        default = [ ];
        description = "Fonts installed into every instance's Proton prefix.";
      };
    };
  };
}
