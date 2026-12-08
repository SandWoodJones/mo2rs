use std::str::FromStr;

use serde::Deserialize;

#[derive(Debug, thiserror::Error)]
#[error("slug {0:?} isn't only ASCII letters, digits, `-` and `_`")]
pub struct SlugError(pub String);

/// The key an instance is defined under in `[instances]` and launched by.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, derive_more::Display)]
#[serde(try_from = "String")]
pub struct Slug(String);

impl TryFrom<String> for Slug {
    type Error = SlugError;

    fn try_from(slug: String) -> Result<Self, Self::Error> {
        let valid = !slug.is_empty()
            && slug
                .chars()
                .all(|char| char.is_ascii_alphanumeric() || char == '-' || char == '_');

        if valid {
            Ok(Self(slug))
        } else {
            Err(SlugError(slug))
        }
    }
}

// `clap` parses `mo2 launch`'s argument through `FromStr`.
impl FromStr for Slug {
    type Err = SlugError;

    fn from_str(slug: &str) -> Result<Self, Self::Err> {
        Self::try_from(slug.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slug_must_be_ascii_letters_digits_dashes_and_underscores() {
        for slug in ["", "skyrim se", "../skyrim"] {
            assert!(Slug::try_from(slug.to_string()).is_err());
        }
        assert!(Slug::try_from("skyrim_se-2".to_string()).is_ok());
    }
}
