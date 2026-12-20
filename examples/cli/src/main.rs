use clap::{Parser, Subcommand, ValueEnum};
use tracing::Level;
use tracing_subscriber::FmtSubscriber;

use crate::{
    account::AccountArgs, auth::AuthArgs, device::DeviceArgs, sideload::SideloadArgs,
    sign::SignArgs,
};

mod account;
mod auth;
mod device;
mod sideload;
mod sign;
mod utils;

/// Sideload iOS apps and interact with developer APIs
#[derive(Debug, Parser)]
#[command(name = "isidecli", version)]
struct Cli {
    /// The log level to use, defaults to INFO if not specified
    #[arg(short, long, global = true)]
    log_level: Option<LogLevel>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, ValueEnum, Clone)]
enum LogLevel {
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Sideloading related iDevice utilities
    #[command(name = "device")]
    Device(DeviceArgs),
    /// Log in or out of your Apple account
    #[command(name = "auth")]
    Auth(AuthArgs),
    /// Interact with Apple Developer APIs
    #[command(name = "account")]
    Account(AccountArgs),
    /// Sideload apps
    #[command(name = "sideload")]
    Sideload(SideloadArgs),
    /// Sign .IPA files
    #[command(name = "sign")]
    Sign(SignArgs),
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    #[allow(deprecated)]
    rustls::crypto::ring::default_provider()
        .install_default()
        .expect("Failed to install rustls crypto provider");
    isideload::init().expect("Failed to initialize error reporting");
    let subscriber = FmtSubscriber::builder()
        .with_max_level(if let Some(level) = cli.log_level {
            match level {
                LogLevel::Error => Level::ERROR,
                LogLevel::Warn => Level::WARN,
                LogLevel::Info => Level::INFO,
                LogLevel::Debug => Level::DEBUG,
                LogLevel::Trace => Level::TRACE,
            }
        } else {
            Level::INFO
        })
        .finish();
    tracing::subscriber::set_global_default(subscriber).expect("setting default subscriber failed");

    let res = match &cli.command {
        Command::Auth(auth_args) => auth::run_auth_command(auth_args).await,
        Command::Account(account_args) => account::run_account_command(account_args).await,
        Command::Device(device_args) => device::run_device_command(device_args).await,
        Command::Sideload(sideload_args) => sideload::run_sideload_command(sideload_args).await,
        Command::Sign(sign_args) => sign::run_sign_command(sign_args).await,
    };

    if let Err(err) = res {
        eprintln!("{}", err);
        std::process::exit(1);
    }
}
