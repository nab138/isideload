// Impactor was used as a reference for v1 apis:
// https://github.com/claration/impactor/blob/2ba32ea43246bd4db0265eb3120d3c72e39f5b22/crates/plume_core/src/developer/v1/app_ids.rs

use crate::dev::{
    app_ids::AppId, developer_session::DeveloperSession, teams::DeveloperTeam, v1::v1_dev_url,
};
use rootcause::{option_ext::OptionExt, prelude::*};
use serde::Deserialize;
use serde_json::{Value, json};

#[cfg_attr(feature = "wasm", async_trait::async_trait(?Send))]
#[cfg_attr(not(feature = "wasm"), async_trait::async_trait)]
pub trait V1AppIdsApi {
    fn developer_session(&mut self) -> &mut DeveloperSession;

    async fn v1_get_app_id(
        &mut self,
        team: &DeveloperTeam,
        app_id: &AppId,
    ) -> Result<Option<V1AppId>, Report> {
        let endpoint = v1_dev_url("bundleIds");

        let query = format!("limit=100&filter[identifier]={}", app_id.identifier);

        let body = json!({
            "teamId": &team.team_id,
            "urlEncodedQueryParams": query
        });

        let response = self
            .developer_session()
            .v1_get(&endpoint, Some(body))
            .await?;
        let response_data: V1AppIdsResponse = serde_json::from_value(response)?;

        let app_id = response_data
            .data
            .into_iter()
            .find(|app| app.attributes.identifier == *app_id.identifier);
        Ok(app_id)
    }

    async fn v1_update_app_id(
        &mut self,
        team: &DeveloperTeam,
        app_id: &AppId,
        capabilities: Vec<String>,
    ) -> Result<V1AppIdResponse, Report> {
        let response_data = self.v1_get_app_id(team, app_id).await?;
        let v1_app_id = response_data.ok_or_report()?;

        let endpoint = v1_dev_url(&format!("bundleIds/{}", v1_app_id.id));

        let bundle_id_capabilities: Vec<Value> = capabilities
            .into_iter()
            .map(|capability_id| {
                json!({
                    "type": "bundleIdCapabilities",
                    "attributes": {
                        "enabled": true,
                        "settings": []
                    },
                    "relationships": {
                        "capability": {
                            "data": {
                                "type": "capabilities",
                                "id": capability_id
                            }
                        }
                    }
                })
            })
            .collect();

        let payload = json!({
            "data": {
                "type": "bundleIds",
                "id": v1_app_id.id,
                "attributes": {
                    "identifier": v1_app_id.attributes.identifier,
                    "seedId": v1_app_id.attributes.seed_id,
                    "teamId": team.team_id,
                    "name": v1_app_id.attributes.name,
                    "wildcard": v1_app_id.attributes.wildcard,
                },
                "relationships": {
                    "bundleIdCapabilities": {
                        "data": bundle_id_capabilities
                    }
                }
            }
        });

        let response = self
            .developer_session()
            .v1_patch(&endpoint, payload)
            .await?;
        let response_data: V1AppIdResponse = serde_json::from_value(response)?;

        Ok(response_data)
    }
}

impl V1AppIdsApi for DeveloperSession {
    fn developer_session(&mut self) -> &mut DeveloperSession {
        self
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct V1AppIdsResponse {
    pub data: Vec<V1AppId>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct V1AppIdResponse {
    pub data: V1AppId,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct V1AppId {
    pub id: String,
    pub attributes: V1AppIDAttributes,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct V1AppIDAttributes {
    pub identifier: String,
    pub seed_id: String,
    pub name: String,
    pub wildcard: bool,
}
