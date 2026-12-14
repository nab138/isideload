use clap::{Parser, Subcommand};
use tracing::Level;
use tracing_subscriber::FmtSubscriber;

use crate::{account::AccountArgs, device::DeviceArgs};

mod account;
mod device;

/// Sideload iOS apps and interact with developer APIs
#[derive(Debug, Parser)]
#[command(name = "isidecli", version)]
struct Cli {
    /// Enable debug logging
    #[arg(short, long, global = true)]
    verbose: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Sideloading related iDevice utilities
    #[command(name = "device")]
    Device(DeviceArgs),
    /// Interact with apple developer APIs
    #[command(name = "account")]
    Account(AccountArgs),
    // #[command(name = "sideload")]
    // Sideload(SideloadArgs),
}

fn main() {
    let cli = Cli::parse();
    rustls::crypto::ring::default_provider()
        .install_default()
        .expect("Failed to install rustls crypto provider");
    isideload::init().expect("Failed to initialize error reporting");
    let subscriber = FmtSubscriber::builder()
        .with_max_level(if cli.verbose {
            Level::DEBUG
        } else {
            Level::INFO
        })
        .finish();
    tracing::subscriber::set_global_default(subscriber).expect("setting default subscriber failed");

    // match &cli.command {
    //     Command::Modify => println!("{}", cli.input),
    // }
}
