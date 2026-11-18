use std::fmt::{self, Display, Formatter};
use std::{ffi::OsStr, str::FromStr};

use serde::Deserialize;

/// The lowercase name Nexus Mods gives a game in its links, like `skyrimspecialedition`.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(from = "String")]
pub struct NxmDomain(String);

impl From<String> for NxmDomain {
    fn from(domain: String) -> Self {
        Self(domain.to_lowercase())
    }
}

impl Display for NxmDomain {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Debug, thiserror::Error)]
#[error("{0} isn't an nxm:// link")]
pub struct NxmUrlError(pub String);

/// A mod manager download link from Nexus Mods, like `nxm://skyrimspecialedition/mods/.../files/...`.
#[derive(Clone)]
pub struct NxmUrl {
    url: String,
    domain: NxmDomain,
}

impl NxmUrl {
    pub const fn domain(&self) -> &NxmDomain {
        &self.domain
    }
}

impl FromStr for NxmUrl {
    type Err = NxmUrlError;

    fn from_str(url: &str) -> Result<Self, Self::Err> {
        // text between `nxm://` and the next `/`.
        let domain = url
            .strip_prefix("nxm://")
            .and_then(|rest| rest.split('/').next())
            .filter(|domain| !domain.is_empty())
            .ok_or_else(|| NxmUrlError(url.to_string()))?;

        Ok(Self {
            url: url.to_string(),
            domain: NxmDomain::from(domain.to_string()),
        })
    }
}

impl AsRef<OsStr> for NxmUrl {
    fn as_ref(&self) -> &OsStr {
        self.url.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_is_for_its_domain_in_any_case() {
        let url: NxmUrl = "nxm://SkyrimSpecialEdition/mods/12604/files/749043?key=a"
            .parse()
            .unwrap();

        assert!(*url.domain() == NxmDomain::from("skyrimspecialedition".to_string()));
    }

    #[test]
    fn a_link_without_a_domain_is_rejected() {
        for url in ["https://www.nexusmods.com/", "nxm://", "nxm:///mods/12604"] {
            assert!(url.parse::<NxmUrl>().is_err(), "{url}");
        }
    }
}
