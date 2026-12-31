use clap::{Args, Subcommand};
use isideload::{
    anisette::remote_v3::ANISETTE_STATE_KEY,
    dev::developer_session::DeveloperSession,
    util::{keyring_storage::KeyringStorage, storage::SideloadingStorage},
};
use rootcause::prelude::*;

use crate::utils::account::{ADSID_KEY, APPLE_ID_KEY, SERVICE_NAME, TOKEN_KEY, get_apple_account};

#[derive(Debug, Args)]
pub(crate) struct AuthArgs {
    #[command(subcommand)]
    action: AuthAction,
}

#[derive(Debug, Subcommand)]
enum AuthAction {
    /// Log in to your Apple account
    Login(LoginArgs),
    /// Log out of your Apple account
    Logout,
    /// Reset stored anisette state (will require 2FA on next login)
    ResetAnisette,
}

#[derive(Debug, Args)]
struct LoginArgs {
    /// Apple ID email to log in with
    #[arg(short, long, env = "APPLE_ID")]
    email: String,
    /// Apple ID password to log in with
    #[arg(short, long, env = "APPLE_PASSWORD")]
    password: String,
    /// The anisette server URL (with or without https:// or http://) to use for login
    #[arg(
        short = 's',
        long,
        env = "ANISETTE_SERVER",
        global = true,
        default_value = "ani.iloader.app"
    )]
    pub anisette_server: String,
}

#[derive(Debug, Args)]
pub(crate) struct OptionalAuthArgs {
    /// Apple ID email to use. If you specify an email and password and are already logged in, this will be used instead.
    #[arg(short, long, env = "APPLE_ID", global = true)]
    pub email: Option<String>,
    /// Apple ID password to use. If you specify an email and password and are already logged in, this will be used instead.
    #[arg(short, long, env = "APPLE_PASSWORD", global = true)]
    pub password: Option<String>,
    /// The anisette server URL (with or without https:// or http://) to use for login
    #[arg(
        short = 's',
        long,
        env = "ANISETTE_SERVER",
        global = true,
        default_value = "ani.iloader.app"
    )]
    pub anisette_server: String,
}

pub async fn run_auth_command(args: &AuthArgs) -> Result<(), Report> {
    let storage = KeyringStorage::new(SERVICE_NAME.to_string());
    match &args.action {
        AuthAction::Login(login_args) => {
            let mut account = get_apple_account(
                &login_args.email,
                &login_args.password,
                &login_args.anisette_server,
            )
            .await?;
            let dev_session = DeveloperSession::from_account(&mut account).await?;
            storage.store(ADSID_KEY, &dev_session.adsid)?;
            storage.store(TOKEN_KEY, &serde_json::to_string(&dev_session.token)?)?;
            storage.store(APPLE_ID_KEY, &login_args.email)?;
            let (first_name, last_name) = account.get_name()?;
            println!("Sucessfully logged in as {} {}", first_name, last_name);
        }
        AuthAction::Logout => {
            if storage.delete(ADSID_KEY)?
                && storage.delete(TOKEN_KEY)?
                && storage.delete(APPLE_ID_KEY)?
            {
                println!("Successfully logged out.");
            } else {
                println!("No existing session found.");
            }
        }
        AuthAction::ResetAnisette => {
            if storage.delete(ANISETTE_STATE_KEY)? {
                println!("Anisette state reset.");
            } else {
                println!("No stored anisette state found.");
            }
        }
    }
    Ok(())
}
