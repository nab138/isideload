use std::collections::HashMap;

use idevice::{
    afc::AfcClient, house_arrest::HouseArrestClient, installation_proxy::InstallationProxyClient,
};
use rootcause::{option_ext::OptionExt, prelude::*};
use serde::Serialize;

const PAIRING_APPS: &[(&str, &str)] = &[
    (
        "SideStore",
        "ALTPairingFile.mobiledevicepairing;PairingFile_RemoteRP.plist;PairingFile_Lockdown.plist",
    ),
    (
        "LiveContainer",
        "SideStore/Documents/ALTPairingFile.mobiledevicepairing",
    ),
    ("Feather", "pairingFile.plist"),
    ("StikDebug", "pairingFile.plist"),
    ("StikDebug (Sideloaded)", "pairingFile.plist"),
    ("StikTest", "stiktest_pairing.plist"),
    ("Protokolle", "pairingFile.plist"),
    ("Antrag", "pairingFile.plist"),
    ("SparseBox", "pairingFile.plist"),
    ("StikStore", "pairingFile.plist"),
    ("ByeTunes", "pairing file/pairingFile.plist"),
    ("Reynard", "pairingFile.plist"),
    ("PanicAnalyzer", "pairingFile.plist"),
];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingAppInfo {
    pub name: String,
    pub bundle_id: String,
    pub path: String,
}

pub async fn installed_pairing_apps(
    installation_proxy: &mut InstallationProxyClient,
) -> Result<Vec<PairingAppInfo>, Report> {
    let installed_apps = installation_proxy
        .get_apps(Some("User"), None)
        .await
        .context("Failed to get installed apps")?;

    let mut installed = HashMap::new();
    for (bundle_id, app) in installed_apps {
        let n = app
            .as_dictionary()
            .and_then(|x| x.get("CFBundleDisplayName").and_then(|x| x.as_string()))
            .ok_or_report()
            .context("Failed to parse installed apps")?;

        if PAIRING_APPS.iter().any(|(name, _)| name == &n) {
            if bundle_id.contains("com.stik.stikdebug") {
                installed.insert(format!("{} (Sideloaded)", n), bundle_id);
            } else {
                installed.insert(n.to_string(), bundle_id);
            }
        }
    }

    let mut result = Vec::new();
    for (name, path) in PAIRING_APPS {
        if let Some(bundle_id) = installed.get(*name) {
            result.push(PairingAppInfo {
                name: name.to_string(),
                bundle_id: bundle_id.to_string(),
                path: path.to_string(),
            });
        }
    }
    Ok(result)
}

pub async fn place_file(
    pairing: &Vec<u8>,
    house_arrest_client: HouseArrestClient,
    bundle_id: &str,
    path: &str,
) -> Result<(), Report> {
    let mut afc_client = house_arrest_client
        .vend_documents(bundle_id)
        .await
        .context("Failed to vend documents")?;

    let files = path.split(';').map(|s| s.trim()).filter(|s| !s.is_empty());
    for file in files {
        place_individual_file(&mut afc_client, pairing.clone(), file.to_string()).await?;
    }

    Ok(())
}

async fn place_individual_file(
    afc_client: &mut AfcClient,
    pairing: Vec<u8>,
    path: String,
) -> Result<(), Report> {
    afc_client
        .mk_dir(format!(
            "/Documents/{}",
            path.rsplit_once('/').map(|x| x.0).unwrap_or("")
        ))
        .await
        .context("Failed to create Documents directory")?;

    let mut file = afc_client
        .open(
            format!("/Documents/{}", path),
            idevice::afc::opcode::AfcFopenMode::Wr,
        )
        .await
        .context("Failed to open file on device")?;

    file.write_entire(&pairing)
        .await
        .context("Failed to write pairing file")?;
    file.close().await.context("Failed to close file")?;

    Ok(())
}
