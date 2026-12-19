use plist::Dictionary;

use crate::dev::{
    developer_session::DeveloperSession,
    device_type::{DeveloperDeviceType::*, dev_request},
};
use rootcause::prelude::*;
use serde::Deserialize;

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DeveloperTeam {
    pub name: Option<String>,
    pub team_id: String,
    pub r#type: Option<String>,
    pub status: Option<String>,
}

#[cfg_attr(feature = "wasm", async_trait::async_trait(?Send))]
#[cfg_attr(not(feature = "wasm"), async_trait::async_trait)]
pub trait TeamsApi {
    fn developer_session(&mut self) -> &mut DeveloperSession;

    async fn list_teams(&mut self) -> Result<Vec<DeveloperTeam>, Report> {
        let (url, body) = dev_request("listTeams", Any, Dictionary::new());
        let response: Vec<DeveloperTeam> = self
            .developer_session()
            .send_dev_request(&url, body, "teams")
            .await
            .context("Failed to list developer teams")?;

        Ok(response)
    }
}

impl TeamsApi for DeveloperSession {
    fn developer_session(&mut self) -> &mut DeveloperSession {
        self
    }
}
