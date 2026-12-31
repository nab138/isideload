use plist::Dictionary;
use plist_macro::{plist, plist_to_xml_string};
use reqwest::header::{HeaderMap, HeaderValue};
use rootcause::{option_ext::OptionExt, prelude::*};
use serde::de::DeserializeOwned;
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{debug, error, warn};
use uuid::Uuid;

use crate::{
    SideloadError,
    anisette::{AnisetteDataGenerator, AnisetteProvider},
    auth::{
        apple_account::{AppToken, AppleAccount},
        grandslam::GrandSlam,
    },
    util::plist::PlistDataExtract,
};

pub use super::app_groups::*;
pub use super::app_ids::*;
pub use super::certificates::*;
pub use super::device_type::DeveloperDeviceType;
pub use super::devices::*;
pub use super::teams::*;

#[derive(Clone)]
pub struct DeveloperSession {
    pub token: AppToken,
    pub adsid: String,
    client: Arc<GrandSlam>,
    anisette_generator: AnisetteDataGenerator,
}

impl DeveloperSession {
    pub fn new(
        token: AppToken,
        adsid: String,
        client: Arc<GrandSlam>,
        anisette_generator: AnisetteDataGenerator,
    ) -> Self {
        DeveloperSession {
            token,
            adsid,
            client,
            anisette_generator,
        }
    }

    pub async fn from_account(account: &mut AppleAccount) -> Result<Self, Report> {
        let token = account
            .get_app_token("xcode.auth")
            .await
            .context("Failed to get xcode token from Apple account")?;

        let spd = account
            .spd
            .as_ref()
            .ok_or_else(|| report!("SPD not available, cannot get adsid"))?;

        Ok(DeveloperSession::new(
            token,
            spd.get_string("adsid")?,
            account.grandslam_client.clone(),
            account.anisette_generator.clone(),
        ))
    }

    pub async fn get_headers(&mut self) -> Result<HeaderMap, Report> {
        let mut headers = self
            .anisette_generator
            .get_anisette_data(self.client.clone())
            .await?
            .get_header_map()?;

        headers.insert(
            "X-Apple-GS-Token",
            HeaderValue::from_str(&self.token.token)?,
        );
        headers.insert("X-Apple-I-Identity-Id", HeaderValue::from_str(&self.adsid)?);

        Ok(headers)
    }

    pub fn get_grandslam_client(&self) -> Arc<GrandSlam> {
        self.client.clone()
    }

    pub async fn v1_headers(&mut self) -> Result<HeaderMap, Report> {
        let mut headers = self
            .get_headers()
            .await
            .context("Failed to get anisette headers")?;
        headers.insert(
            "Content-Type",
            HeaderValue::from_static("application/vnd.api+json"),
        );
        headers.insert(
            "Accept",
            HeaderValue::from_static("application/vnd.api+json"),
        );
        Ok(headers)
    }

    pub async fn v1_patch(
        &mut self,
        url: &str,
        body: serde_json::Value,
    ) -> Result<serde_json::Value, Report> {
        let headers = self.v1_headers().await?;
        let response = self
            .get_grandslam_client()
            .patch(url)?
            .headers(headers)
            .json(&body)
            .send()
            .await?
            .text()
            .await
            .context("Failed to read v1 developer response text")?;

        let json: serde_json::Value = serde_json::from_str(&response)?;

        Self::check_v1_errors(&json)?;

        Ok(json)
    }

    pub async fn v1_get(
        &mut self,
        url: &str,
        body: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, Report> {
        let mut headers = self.v1_headers().await?;
        headers.insert("X-HTTP-Method-Override", HeaderValue::from_static("GET"));
        let response = self
            .get_grandslam_client()
            .post(url)?
            .headers(headers)
            .json(&body)
            .send()
            .await?
            .error_for_status()?
            .text()
            .await
            .context("Failed to read v1 developer response text")?;

        debug!("V1 response ({}): {}", url, response);

        let json: serde_json::Value = serde_json::from_str(&response)?;

        Self::check_v1_errors(&json)?;

        Ok(json)
    }

    fn check_v1_errors(json: &serde_json::Value) -> Result<(), Report> {
        if let Some(errors) = json.get("errors") {
            if let Some(error) = errors.get(0) {
                let code = error
                    .get("resultCode")
                    .ok_or_report()?
                    .as_i64()
                    .ok_or_report()?;
                let detail = error
                    .get("detail")
                    .or(error.get("title"))
                    .and_then(|e| e.as_str())
                    .unwrap_or("Unknown V1 error");
                Err(SideloadError::DeveloperError(code, detail.to_string()))?
            } else {
                warn!(
                    "Recieved error from V1 API but it was not an array! {:?}",
                    errors
                );
            }
        }
        Ok(())
    }

    async fn send_dev_request_internal(
        &mut self,
        url: &str,
        body: impl Into<Option<Dictionary>>,
    ) -> Result<(Dictionary, Option<SideloadError>), Report> {
        let body = body.into().unwrap_or_else(Dictionary::new);

        let base = plist!(dict {
            "clientId": "XABBG36SBA",
            "protocolVersion": "QH65B2",
            "requestId": Uuid::new_v4().to_string().to_uppercase(),
            "userLocale": ["en_US"],
        });

        let body = base.into_iter().chain(body).collect();

        let text = self
            .client
            .post(url)?
            .body(plist_to_xml_string(&body))
            .headers(
                self.get_headers()
                    .await
                    .context("Failed to get anisette headers")?,
            )
            .send()
            .await?
            .error_for_status()
            .context("Developer request failed")?
            .text()
            .await
            .context("Failed to read developer request response text")?;

        let dict: Dictionary = plist::from_bytes(text.as_bytes())
            .context("Failed to parse developer request plist")?;

        // All this error handling is here to ensure that:
        // 1. We always warn/log errors from the server even if it returns the expected data
        // 2. We return server errors if the expected data is missing
        // 3. We return parsing errors if there is no server error but the expected data is missing
        let response_code = dict.get("resultCode").and_then(|v| v.as_signed_integer());
        let mut server_error: Option<SideloadError> = None;
        if let Some(code) = response_code {
            if code != 0 {
                let result_string = dict
                    .get("resultString")
                    .and_then(|v| v.as_string())
                    .unwrap_or("No error message given.");
                let user_string = dict
                    .get("userString")
                    .and_then(|v| v.as_string())
                    .unwrap_or(result_string);
                server_error = Some(SideloadError::DeveloperError(code, user_string.to_string()));

                error!(
                    "Developer request returned error code {}: {} ({})",
                    code, user_string, result_string
                );
            }
        } else {
            warn!("No resultCode in developer request response");
        }

        Ok((dict, server_error))
    }

    pub async fn send_dev_request<T: DeserializeOwned>(
        &mut self,
        url: &str,
        body: impl Into<Option<Dictionary>>,
        response_key: &str,
    ) -> Result<T, Report> {
        let (dict, server_error) = self.send_dev_request_internal(url, body).await?;

        let result: Result<T, _> = dict.get_struct(response_key);

        if result.is_err()
            && let Some(err) = server_error
        {
            bail!(err);
        }

        Ok(result.context("Failed to extract developer request result")?)
    }

    pub async fn send_dev_request_no_response(
        &mut self,
        url: &str,
        body: impl Into<Option<Dictionary>>,
    ) -> Result<Dictionary, Report> {
        let (dict, server_error) = self.send_dev_request_internal(url, body).await?;

        if let Some(err) = server_error {
            bail!(err);
        }

        Ok(dict)
    }

    pub fn get_anisette_provider(&self) -> Arc<RwLock<dyn AnisetteProvider + Send + Sync>> {
        self.anisette_generator.get_provider()
    }
}
