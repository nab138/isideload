// Impactor was used as a reference for v1 apis:
// https://github.com/claration/impactor/blob/2ba32ea43246bd4db0265eb3120d3c72e39f5b22/crates/plume_core/src/developer/v1/capabilities.rs

use crate::dev::{
    app_ids::AppId,
    developer_session::DeveloperSession,
    teams::DeveloperTeam,
    v1::{app_ids::V1AppIdsApi, v1_dev_url},
};
use plist::Dictionary;
use rootcause::prelude::*;
use serde::Deserialize;
use serde_json::json;
use std::collections::HashSet;
use tracing::{debug, info};

const FREE_BLOCKED_CAPS: &[&str] = &[
    "AUTOFILL_CREDENTIAL_PROVIDER",
    "APPLE_ID_AUTH",
    "MERCHANT_ACCESSIBILITY_CONTROL",
    "ICLOUD",
    "NETWORK_SLICING",
    "ICLOUD_EXTENDED_SHARE_ACCESS",
    "IN_APP_PURCHASE",
    "MDM_MANAGED_ASSOCIATED_DOMAINS",
    "JOURNALING_SUGGESTIONS",
];

#[cfg_attr(feature = "wasm", async_trait::async_trait(?Send))]
#[cfg_attr(not(feature = "wasm"), async_trait::async_trait)]
pub trait CapabilitiesApi {
    fn developer_session(&mut self) -> &mut DeveloperSession;

    async fn v1_list_capabilities(
        &mut self,
        team: &DeveloperTeam,
    ) -> Result<CapabilitiesResponse, Report> {
        let endpoint = v1_dev_url("capabilities");

        let body = json!({
            "teamId": team.team_id,
            "urlEncodedQueryParams": "filter[platform]=IOS"
        });

        let response = self
            .developer_session()
            .v1_get(&endpoint, Some(body))
            .await?;
        let response_data: CapabilitiesResponse = serde_json::from_value(response)?;

        Ok(response_data)
    }

    async fn v1_apply_capabilities_for_entitlements(
        &mut self,
        team: &DeveloperTeam,
        app_id: &AppId,
        entitlements: &Dictionary,
    ) -> Result<(), Report> {
        let capabilities = self.v1_list_capabilities(team).await?.data;
        let entitlement_keys: HashSet<&str> = entitlements.keys().map(|k| k.as_str()).collect();

        debug!("Entitlement capabilities: {:?}", entitlement_keys);

        let caps_to_enable: Vec<String> = capabilities
            .iter()
            .filter(|c| !FREE_BLOCKED_CAPS.contains(&c.id.as_str()))
            .filter_map(|c| {
                c.attributes
                    .entitlements
                    .as_ref()?
                    .iter()
                    .find(|e| entitlement_keys.contains(e.profile_key.as_str()))
                    .map(|_| c.id.clone())
            })
            .collect();

        info!("Enabling capabilities: {:?}", caps_to_enable);

        self.developer_session()
            .v1_update_app_id(team, app_id, caps_to_enable)
            .await?;

        Ok(())
    }
}

impl CapabilitiesApi for DeveloperSession {
    fn developer_session(&mut self) -> &mut DeveloperSession {
        self
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CapabilitiesResponse {
    pub data: Vec<Capability>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Capability {
    pub id: String,
    pub attributes: CapAttributes,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CapAttributes {
    pub entitlements: Option<Vec<CapEntitlement>>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CapEntitlement {
    pub profile_key: String,
}
