{
  lib,
  ...
}:
{
  options.programs.modorganizer2.settings = lib.mkOption {
    type = lib.types.submodule {
      options.nexus = lib.mkOption {
        type = lib.types.nullOr (
          # `attrTag` accepts exactly one of `key_file` and `key`, so `[nexus]` never holds both.
          lib.types.attrTag {
            key_file = lib.mkOption {
              type = lib.types.str;
              description = "The file holding the key.";
            };
            key = lib.mkOption {
              type = lib.types.str;
              description = "The key itself, written into the config.";
            };
          }
        );
        default = null;
        example = lib.literalExpression ''{ key_file = "/run/secrets/nexus-mods-key"; }'';
        description = "The Nexus Mods personal API key used by `mo2 nexus`, given by exactly one of `key_file` and `key`.";
      };
    };
  };
}
