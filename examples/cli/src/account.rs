use clap::{Args, Subcommand};

#[derive(Debug, Args)]
pub(crate) struct AccountArgs {
    #[command(subcommand)]
    action: AccountAction,
    #[arg(short, long, env = "APPLE_ID")]
    email: String,
    #[arg(short, long, env = "APPLE_PASSWORD")]
    password: String,
}

#[derive(Debug, Subcommand)]
enum AccountAction {
    ListCertificates,
    RevokeCertificates,
}
