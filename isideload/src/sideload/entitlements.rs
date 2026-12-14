// Code adapted from:
// https://github.com/claration/impactor/blob/2ba32ea43246bd4db0265eb3120d3c72e39f5b22/crates/plume_core/src/utils/mod.rs

use apple_codesign_quick::{ProvisioningProfile, macho};
use plist::{Dictionary, Value};
use regex::Regex;
use rootcause::{Report, option_ext::OptionExt};

use crate::{dev::app_ids::Profile, sideload::bundle::Bundle};

pub const TEAM_ID_REGEX: &str = r"^[A-Z0-9]{10}\.";

pub fn get_entitlements(
    team_id: &str,
    bundle: &Bundle,
    profile: &Profile,
) -> Result<Dictionary, Report> {
    let bin_entitlements = macho::read_macho_entitlements(&bundle.executable().ok_or_report()?)?;
    let parsed_profile = ProvisioningProfile::parse(profile.encoded_profile.as_ref())?;
    let mut entitlements = parsed_profile.entitlements().clone();
    let regex = Regex::new(TEAM_ID_REGEX)?;

    if let Some(bin_entitlements) = bin_entitlements {
        if let Some(Value::Array(groups)) = bin_entitlements.get("keychain-access-groups") {
            entitlements.insert(
                "keychain-access-groups".to_string(),
                Value::Array(groups.clone()),
            );
        }

        if let Some(Value::Array(groups)) = entitlements.get_mut("keychain-access-groups") {
            groups.retain(|g| matches!(g, Value::String(s) if regex.is_match(s)));
        }

        if let Some(Value::Array(groups)) = entitlements.get_mut("keychain-access-groups") {
            for group in groups.iter_mut() {
                if let Value::String(s) = group {
                    if regex.is_match(s) {
                        *s = format!("{}.{}", team_id, &s[11..]);
                    }
                }
            }
        }
    }

    Ok(entitlements)
}
