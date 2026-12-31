use std::sync::Arc;

use isideload::{
    anisette::{AnisetteClientInfo, AnisetteDataGenerator, remote_v3::RemoteV3AnisetteProvider},
    auth::{
        apple_account::{
            AppToken, AppleAccount, TwoFactorCallbackParams, TwoFactorCallbackResponse,
        },
        grandslam::GrandSlam,
    },
    dev::{
        certificates::DevelopmentCertificate, developer_session::DeveloperSession,
        teams::DeveloperTeam,
    },
    sideload::{
        SideloaderBuilder, TeamSelection,
        builder::{ExtensionsBehavior, ExtensionsBehaviorSelection, MaxCertsBehavior},
        sideloader::Sideloader,
    },
    util::{
        callbacks::{ExtensionsBehaviorCallbackBox, MaxCertsCallbackBox},
        keyring_storage::KeyringStorage,
        storage::SideloadingStorage,
    },
};
use rootcause::prelude::*;
use tokio::sync::RwLock;
use tracing::warn;

pub(crate) static SERVICE_NAME: &str = "isidecli";
pub(crate) static ADSID_KEY: &str = "adsid";
pub(crate) static TOKEN_KEY: &str = "token";
pub(crate) static APPLE_ID_KEY: &str = "apple_id";

pub async fn get_developer_session(
    email: Option<String>,
    password: Option<String>,
    anisette_server: &str,
) -> Result<DeveloperSession, Report> {
    if let (Some(email), Some(password)) = (email, password) {
        let mut account = get_apple_account(&email, &password, anisette_server).await?;
        let session = DeveloperSession::from_account(&mut account).await?;
        return Ok(session);
    }

    let storage = KeyringStorage::new(SERVICE_NAME.to_string());
    let adsid = storage.retrieve(ADSID_KEY);
    let token = storage.retrieve(TOKEN_KEY);

    if let (Ok(adsid), Ok(token)) = (adsid, token) {
        if let (Some(adsid), Some(token)) = (adsid, token) {
            if let Ok(token) = serde_json::from_str::<AppToken>(&token) {
                // TODO: check expiry
                let generator = AnisetteDataGenerator::new(Arc::new(RwLock::new(
                    get_anisette_provider(anisette_server)?,
                )));
                let client =
                    GrandSlam::new(generator.get_client_info().await?, false, None).await?;
                let session = DeveloperSession::new(token, adsid, Arc::new(client), generator);
                return Ok(session);
            } else {
                warn!("Failed to deserialize token from keyring");
            }
        }
    } else {
        warn!("Failed to retrieve adsid or token from keyring")
    }

    bail!("No valid session found and no credentials provided.");
}

pub fn get_anisette_provider(server: &str) -> Result<RemoteV3AnisetteProvider, Report> {
    if server.is_empty() {
        bail!("Anisette server URL cannot be empty");
    }
    let url = if !server.starts_with("http://") && !server.starts_with("https://") {
        format!("https://{}", server)
    } else {
        server.to_string()
    };
    let anisette_provider = RemoteV3AnisetteProvider::default_provider()?
        .set_url(&url)
        .set_storage(Box::new(KeyringStorage::new(SERVICE_NAME.to_string())))
        .set_client_info_override(Some(AnisetteClientInfo {
            client_info:
                "<MacBookPro17,1> <Mac OS X;27.2.1;26B131> <com.apple.AuthKit/1 (com.apple.akd/1.0)>"
                    .to_string(),
            user_agent: "akd/1.0 CFNetwork/3896.200.61 Darwin/27.2.0".to_string(),
        }));
    Ok(anisette_provider)
}

pub async fn get_apple_account(
    email: &str,
    password: &str,
    anisette_server: &str,
) -> Result<AppleAccount, Report> {
    let get_2fa_code = async |params: TwoFactorCallbackParams| {
        let mut code = String::new();

        if params.unknown {
            println!(
                "The most recently attempted 2FA Method failed, please try a different method."
            );
        } else {
            println!(
                "Enter the 2FA code sent to {}:",
                if params.sms {
                    params
                        .numbers
                        .iter()
                        .find(|n| n.id == params.selected_number_id.unwrap())
                        .unwrap()
                        .number_with_dial_code
                        .clone()
                } else {
                    "your devices".to_string()
                }
            );
        }

        let other_numbers: Vec<_> = params
            .numbers
            .iter()
            .filter(|n| Some(n.id) != params.selected_number_id)
            .collect();

        if params.unknown {
            println!("Enter \"d\" to have the code sent to your devices.");
        }
        if params.sms && !params.unknown {
            println!("Or, enter \"d\" to have the code sent to your devices instead.");
        }

        if !other_numbers.is_empty() {
            println!(
                "Or, select one of these numbers to receive the code instead. (Type \"p<id>\" to select, e.g. \"p1\"):"
            );
            for n in other_numbers.iter() {
                println!("ID {}: {}", n.id, n.number_with_dial_code);
            }
        }

        if !params.unknown {
            println!("Enter \"r\" to resend the code.");
        }

        std::io::stdin().read_line(&mut code).unwrap();

        if code.trim().starts_with('p') {
            let selected_id = code.trim()[1..].parse::<u32>().unwrap();
            return Ok(TwoFactorCallbackResponse::SendSms(selected_id));
        }

        if code.trim() == "d" {
            return Ok(TwoFactorCallbackResponse::SendToDevices);
        }

        if code.trim() == "r" && !params.unknown {
            return Ok(TwoFactorCallbackResponse::ResendCode);
        }

        Ok(TwoFactorCallbackResponse::SubmitCode(
            code.trim().to_string(),
        ))
    };

    AppleAccount::builder(&email)
        .anisette_provider(get_anisette_provider(anisette_server)?)
        .login(&password, get_2fa_code)
        .await
}

pub async fn get_sideloader(
    email: Option<String>,
    password: Option<String>,
    extensions_behavior: ExtensionsBehavior,
    anisette_server: &str,
) -> Result<Sideloader<MaxCertsCallbackBox, ExtensionsBehaviorCallbackBox>, Report> {
    let dev_session =
        get_developer_session(email.clone(), password.clone(), anisette_server).await?;
    let storage = KeyringStorage::new(SERVICE_NAME.to_string());
    let apple_id = match email {
        Some(id) => id,
        None => {
            let apple_id = storage.retrieve(APPLE_ID_KEY)?;
            if let Some(apple_id) = apple_id {
                apple_id
            } else {
                bail!("No Apple ID provided and no existing session found.");
            }
        }
    };
    let team_selection_prompt = |teams: &Vec<DeveloperTeam>| {
        println!("Please select a team:");
        for (index, team) in teams.iter().enumerate() {
            println!(
                "{}: {} ({})",
                index + 1,
                team.name.as_deref().unwrap_or("<Unnamed>"),
                team.team_id
            );
        }
        let mut input = String::new();
        std::io::stdin().read_line(&mut input).unwrap();
        let selection = input.trim().parse::<usize>().ok()?;
        if selection == 0 || selection > teams.len() {
            return None;
        }
        Some(teams[selection - 1].team_id.clone())
    };

    let cert_selection_prompt: MaxCertsCallbackBox =
        Box::new(|certs: Vec<DevelopmentCertificate>| {
            Box::pin(async move {
                println!(
                    "Maximum number of certificates reached. Please select certificates to revoke:"
                );
                for (index, cert) in certs.iter().enumerate() {
                    println!(
                        "({}) {}: {}",
                        index + 1,
                        cert.name.as_deref().unwrap_or("<Unnamed>"),
                        cert.machine_name.as_deref().unwrap_or("<No Machine Name>"),
                    );
                }
                println!("Enter the numbers of the certificates to revoke, separated by commas:");
                let mut input = String::new();
                std::io::stdin().read_line(&mut input).unwrap();
                let selections: Vec<usize> = input
                    .trim()
                    .split(',')
                    .filter_map(|s| s.trim().parse::<usize>().ok())
                    .filter(|&n| n > 0 && n <= certs.len())
                    .collect();
                if selections.is_empty() {
                    return Ok(None);
                }
                Ok(Some(
                    selections
                        .into_iter()
                        .map(|n| certs[n - 1].serial_number.clone().unwrap_or_default())
                        .collect::<Vec<_>>(),
                ))
            })
        });

    Ok(SideloaderBuilder::new(dev_session, apple_id.to_string())
        .team_selection(TeamSelection::PromptOnce(team_selection_prompt))
        .max_certs_behavior(MaxCertsBehavior::Prompt(cert_selection_prompt))
        .extensions_behavior(ExtensionsBehaviorSelection::Fixed(extensions_behavior))
        .storage(Box::new(KeyringStorage::new("minimal".to_string())))
        .machine_name("isideload-minimal".to_string())
        .build())
}
