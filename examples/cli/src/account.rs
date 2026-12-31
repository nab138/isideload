use clap::{Args, Subcommand};
use isideload::{dev::certificates::CertificatesApi, sideload::builder::ExtensionsBehavior};
use rootcause::prelude::*;

use crate::{auth::OptionalAuthArgs, utils::account::get_sideloader};

#[derive(Debug, Args)]
pub(crate) struct AccountArgs {
    #[command(flatten)]
    auth: OptionalAuthArgs,
    #[command(subcommand)]
    action: AccountAction,
}

#[derive(Debug, Subcommand)]
enum AccountAction {
    /// List development certificates
    ListCertificates,
    /// Revoke a specific development certificate
    RevokeCertificate(RevokeCertificatesArgs),
}

#[derive(Debug, Args)]
pub(crate) struct RevokeCertificatesArgs {
    /// Serial number of the certificate to revoke (look it up using the list-certificates command)
    serial_number: String,
}

pub async fn run_account_command(args: &AccountArgs) -> Result<(), Report> {
    let mut sideloader = get_sideloader(
        args.auth.email.clone(),
        args.auth.password.clone(),
        ExtensionsBehavior::RegisterAll,
        &args.auth.anisette_server,
    )
    .await?;

    let mut dev_session = sideloader.get_dev_session().clone();
    let team = sideloader.get_team().await?;

    match &args.action {
        AccountAction::ListCertificates => {
            let certs = dev_session.list_all_development_certs(&team, None).await?;
            for cert in certs {
                println!(
                    "Name: {}, Machine: {}, Serial: {}",
                    cert.name.as_deref().unwrap_or("<Unnamed>"),
                    cert.machine_name.as_deref().unwrap_or("<No Machine Name>"),
                    cert.serial_number
                        .as_deref()
                        .unwrap_or("<No Serial Number>")
                );
            }
        }
        AccountAction::RevokeCertificate(args) => {
            dev_session
                .revoke_development_cert(&team, &args.serial_number, None)
                .await?;
            println!(
                "Successfully revoked certificate with serial number: {}",
                args.serial_number
            );
        }
    }
    Ok(())
}
