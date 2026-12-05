use crate::{
    SideloadError,
    anisette::AnisetteData,
    auth::{
        apple_account::{AppleAccount, LoginState, TrustedNumber},
        grandslam::GrandSlamErrorChecker,
    },
    util::plist::PlistDataExtract,
};
use base64::{Engine, prelude::BASE64_STANDARD};
use http::HeaderMap;
use plist::Dictionary;
use rootcause::prelude::*;
use serde::Deserialize;
use tracing::{debug, error, info, warn};

#[derive(Debug, Clone)]
pub struct SMSTwoFactorError {
    pub code: String,
    pub title: String,
    pub message: String,
}

#[derive(Debug)]
pub(crate) enum SmsSendOutcome {
    Sent,
    ActiveChallenge,
    /// Apple rejected the requested phone number id but supplied the
    /// numbers that are actually valid on the account.
    StaleNumber(Vec<TrustedNumber>),
    ServiceError(SMSTwoFactorError),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SmsChallengeResponse {
    mode: String,
    #[serde(rename = "type")]
    challenge_type: String,
    authentication_type: String,
    trusted_phone_numbers: Vec<TrustedNumber>,
    trusted_phone_number: TrustedNumber,
    security_code: SmsSecurityCode,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SmsSecurityCode {
    length: u8,
    too_many_codes_sent: bool,
    too_many_codes_validated: bool,
    security_code_locked: bool,
    security_code_cooldown: bool,
}

impl AppleAccount {
    pub(crate) async fn send_sms_2fa(&mut self, id: u32) -> Result<LoginState, Report> {
        let anisette_data = self
            .anisette_generator
            .get_anisette_data(self.grandslam_client.clone())
            .await
            .context("Failed to get anisette data for 2FA")?;

        //let request_code_url = self.grandslam_client.get_url("secondaryAuth")?;

        // self.grandslam_client
        //     .get_sms(&request_code_url)?
        //     .headers(self.build_2fa_headers(&anisette_data).await?)
        //     .send()
        //     .await
        //     .context("Failed to request SMS 2FA")?
        //     .error_for_status()
        //     .context("SMS 2FA request failed")?;

        let send_body = serde_json::json!({
            "phoneNumber": {
                "id": id
            },
            "mode": "sms"
        });

        let res = self
            .grandslam_client
            .put_sms("https://gsa.apple.com/auth/verify/phone")?
            .headers(self.build_2fa_headers(&anisette_data).await?)
            .body(send_body.to_string())
            .send()
            .await
            .context("Failed to request SMS 2FA")?;

        let status = res.status();
        let text = if status.is_success() {
            String::new()
        } else {
            res.text()
                .await
                .context("Failed to read SMS 2FA response text")?
        };

        match Self::classify_sms_send_response(status.as_u16(), &text, id)? {
            SmsSendOutcome::Sent => {
                info!("SMS 2FA request sent");
            }
            SmsSendOutcome::ActiveChallenge => {
                info!("SMS 2FA challenge already active, proceeding to verification");
            }
            SmsSendOutcome::StaleNumber(numbers) => {
                warn!(
                    "SMS 2FA requested for unknown phone number id {}, Apple reported different trusted numbers",
                    id
                );
                if !numbers.is_empty() {
                    self.trusted_phone_numbers = Some(numbers);
                } else {
                    self.update_trusted_numbers().await;
                }
                self.last_error = Some(
                    "The phone number on file could not be used for SMS verification, please select a different method"
                        .into(),
                );
                return Ok(LoginState::NeedsUnknown2FA);
            }
            SmsSendOutcome::ServiceError(error) => {
                if error.code == "-28248" {
                    warn!("{} - {}", error.title, error.message);
                    self.last_error = format!("{} - {}", error.title, error.message).into();
                    return Ok(LoginState::NeedsUnknown2FA);
                }

                if matches!(error.code.as_str(), "-22979" | "-22981") {
                    // Apple refused to send a new SMS, but the last code sent is
                    // still valid: keep the selected number and let the user
                    // enter it without triggering another send.
                    warn!("{} - {}", error.title, error.message);
                    self.last_error = format!("{} - {}", error.title, error.message).into();
                    return Ok(LoginState::NeedsSMS2FAVerification(id));
                }

                bail!(
                    "SMS 2FA request failed (code {}): {} - {}",
                    error.code,
                    error.title,
                    error.message
                );
            }
        }

        Ok(LoginState::NeedsSMS2FAVerification(id))
    }

    pub(crate) async fn verify_sms_2fa(
        &mut self,
        code: String,
        id: u32,
    ) -> Result<LoginState, Report> {
        let anisette_data = self
            .anisette_generator
            .get_anisette_data(self.grandslam_client.clone())
            .await
            .context("Failed to get anisette data for 2FA")?;

        let body = serde_json::json!({
            "securityCode": {
                "code": code
            },
            "phoneNumber": {
                "id": id
            },
            "mode": "sms"
        });

        let res = self
            .grandslam_client
            .post_sms("https://gsa.apple.com/auth/verify/phone/securitycode")?
            .headers(self.build_2fa_headers(&anisette_data).await?)
            .body(body.to_string())
            .send()
            .await
            .context("Failed to submit SMS 2FA code")?;

        let status = res.status();
        let text = res
            .text()
            .await
            .context("Failed to read SMS 2FA error response text")?;
        if !status.is_success() {
            // try to parse as json, if it fails, just bail with the text
            let error = Self::parse_sms_error(text, status.as_u16())?;

            if error.code == "-21669" {
                // Incorrect Verification Code, let the user try again
                warn!("{} - {}", error.title, error.message);
                self.last_error = format!("{} - {}", error.title, error.message).into();
                return Ok(LoginState::NeedsSMS2FAVerification(id));
            }

            bail!(
                "SMS 2FA code submission failed (code {}): {} - {}",
                error.code,
                error.title,
                error.message
            );
        };

        debug!("SMS 2FA completed, need to login again");
        Ok(LoginState::NeedsLogin)
    }

    pub(crate) fn classify_sms_send_response(
        status: u16,
        text: &str,
        requested_number_id: u32,
    ) -> Result<SmsSendOutcome, Report> {
        if (200..300).contains(&status) {
            return Ok(SmsSendOutcome::Sent);
        }

        if let Some(error) = Self::parse_sms_service_error(text) {
            return Ok(SmsSendOutcome::ServiceError(error));
        }

        if status == 412
            && let Ok(challenge) = serde_json::from_str::<SmsChallengeResponse>(text)
            && challenge.mode == "sms"
            && challenge.challenge_type == "verification"
            && challenge.authentication_type == "hsa2"
            && challenge.security_code.length == 6
            && !challenge.security_code.too_many_codes_sent
            && !challenge.security_code.too_many_codes_validated
            && !challenge.security_code.security_code_locked
            && !challenge.security_code.security_code_cooldown
        {
            if challenge.trusted_phone_number.id == requested_number_id
                && challenge
                    .trusted_phone_numbers
                    .iter()
                    .any(|number| number.id == requested_number_id)
            {
                return Ok(SmsSendOutcome::ActiveChallenge);
            }

            return Ok(SmsSendOutcome::StaleNumber(challenge.trusted_phone_numbers));
        }

        bail!(
            "SMS 2FA request failed with http status {}: {}",
            status,
            text
        );
    }

    pub(crate) fn parse_sms_service_error(text: &str) -> Option<SMSTwoFactorError> {
        let json = serde_json::from_str::<serde_json::Value>(text).ok()?;
        let first_error = json.get("serviceErrors")?.as_array()?.first()?;
        let code = first_error
            .get("code")
            .and_then(|c| c.as_str())
            .unwrap_or("unknown");
        let title = first_error
            .get("title")
            .and_then(|t| t.as_str())
            .unwrap_or("No title provided");
        let message = first_error
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("No message provided");

        Some(SMSTwoFactorError {
            code: code.to_string(),
            title: title.to_string(),
            message: message.to_string(),
        })
    }

    pub(crate) fn parse_sms_error(text: String, status: u16) -> Result<SMSTwoFactorError, Report> {
        Self::parse_sms_service_error(&text).ok_or_else(|| {
            report!(
                "SMS 2FA code submission failed with http status {}: {}",
                status,
                text
            )
        })
    }

    pub(crate) async fn update_trusted_numbers(&mut self) {
        if self.trusted_phone_numbers.is_some() {
            return;
        }
        match self.get_trusted_numbers().await {
            Ok(numbers) => {
                self.trusted_phone_numbers = Some(numbers);
            }
            Err(report) => {
                // Doesn't need to be a fatal error for users who have trusted devices
                error!("Failed to retrieve trusted phone numbers:\n{}", report);
            }
        };
    }

    pub(crate) async fn get_trusted_numbers(&mut self) -> Result<Vec<TrustedNumber>, Report> {
        let anisette_data = self
            .anisette_generator
            .get_anisette_data(self.grandslam_client.clone())
            .await
            .context("Failed to get anisette data for 2FA")?;

        let res = self
            .grandslam_client
            .get_sms("https://gsa.apple.com/auth")?
            .headers(self.build_2fa_headers(&anisette_data).await?)
            .send()
            .await?;

        let status = res.status().as_u16();
        let text = res
            .text()
            .await
            .context("Failed to read SMS 2FA error response text")?;
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text)
            && let Some(numbers) = json.get("trustedPhoneNumbers")
        {
            let numbers: Vec<TrustedNumber> = serde_json::from_value(numbers.clone())
                .context("Failed to parse trusted phone numbers")?;
            debug!(
                "Retrieved {} trusted phone numbers (status {}): {:?}",
                numbers.len(),
                status,
                numbers
            );
            return Ok(numbers);
        }

        bail!(
            "Failed to retrieve trusted phone numbers (status {}): {}",
            status,
            text
        );
    }

    pub(crate) fn select_number(&self, selected_number_id: u32) -> Result<LoginState, Report> {
        let numbers = self.trusted_phone_numbers.clone().unwrap_or_default();
        if let Some(number) = numbers.iter().find(|n| n.id == selected_number_id) {
            debug!("Selected trusted number: {}", number.number_with_dial_code);
            return Ok(LoginState::NeedsSMS2FA(number.id));
        }
        bail!("Selected trusted number ID not found in trusted numbers");
    }

    pub(crate) async fn build_2fa_headers(
        &self,
        anisette_data: &AnisetteData,
    ) -> Result<HeaderMap, Report> {
        let mut headers = anisette_data.get_header_map()?;

        let spd = self
            .spd
            .as_ref()
            .ok_or_else(|| report!("SPD data not available, cannot build 2FA headers"))?;

        let adsid = spd
            .get_str("adsid")
            .context("Failed to build 2FA headers")?;
        let token = spd
            .get_str("GsIdmsToken")
            .context("Failed to build 2FA headers")?;
        let identity = BASE64_STANDARD.encode(format!("{}:{}", adsid, token));

        headers.insert(
            "X-Apple-Identity-Token",
            reqwest::header::HeaderValue::from_str(&identity)?,
        );
        headers.insert(
            "X-Apple-I-MD-RINFO",
            reqwest::header::HeaderValue::from_str(&anisette_data.routing_info)?,
        );

        Ok(headers)
    }

    pub(crate) async fn send_trusted_device_2fa(&mut self) -> Result<(), Report> {
        debug!("Trusted device 2FA required");

        let anisette_data = self
            .anisette_generator
            .get_anisette_data(self.grandslam_client.clone())
            .await
            .context("Failed to get anisette data for 2FA")?;

        let request_code_url = self
            .grandslam_client
            .get_url("trustedDeviceSecondaryAuth")?;

        self.grandslam_client
            .get(&request_code_url)?
            .headers(self.build_2fa_headers(&anisette_data).await?)
            .send()
            .await
            .context("Failed to request trusted device 2fa")?
            .error_for_status()
            .context("Trusted device 2FA request failed")?;

        info!("Trusted device 2FA request sent");

        Ok(())
    }

    pub(crate) async fn verify_trusted_device_2fa(
        &mut self,
        code: String,
    ) -> Result<LoginState, Report> {
        let anisette_data = self
            .anisette_generator
            .get_anisette_data(self.grandslam_client.clone())
            .await
            .context("Failed to get anisette data for 2FA")?;

        let submit_code_url = self.grandslam_client.get_url("validateCode")?;

        let res = self
            .grandslam_client
            .get(&submit_code_url)?
            .headers(self.build_2fa_headers(&anisette_data).await?)
            .header("security-code", code)
            .send()
            .await
            .context("Failed to submit trusted device 2fa code")?
            .error_for_status()
            .context("Trusted device 2FA code submission failed")?
            .text()
            .await
            .context("Failed to read trusted device 2FA response text")?;

        let plist: Dictionary = plist::from_bytes(res.as_bytes())
            .context("Failed to parse trusted device response plist")
            .attach_with(|| res.clone())?;
        let res = plist
            .check_grandslam_error()
            .context("Trusted device 2FA rejected");
        if let Err(ref report) = res {
            for cause in report.iter_reports() {
                if let Some(err) = cause.downcast_current_context::<SideloadError>() {
                    #[allow(clippy::collapsible_match)]
                    if let &SideloadError::AuthWithMessage(code, ref message) = err {
                        #[allow(clippy::single_match)] // may add more cases in the future
                        match code {
                            // Incorrect Verification Code, let the user try again
                            -21669 => {
                                warn!("{} - {}", code, message);
                                self.last_error = format!("{} - {}", code, message).into();

                                return Ok(LoginState::NeedsDevice2FAVerification);
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        res?;

        debug!("Trusted device 2FA completed, need to login again");

        Ok(LoginState::NeedsLogin)
    }
}
