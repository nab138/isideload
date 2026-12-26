// used https://github.com/jkcoxson/idevice_pair/ as a guide
use idevice::{
    IdeviceError, IdeviceService,
    lockdown::LockdownClient,
    pairing_file::PairingFile,
    provider::IdeviceProvider,
    remote_pairing::{RemotePairingLockdownService, RpPairingFile},
};
use isideload::util::{device::IdeviceInfo, storage::SideloadingStorage};
use plist_macro::{plist, plist_to_xml_bytes};
use rootcause::{option_ext::OptionExt, prelude::*};
use tracing::{info, warn};

async fn generate_lockdown_plist(
    mut pairing_file: PairingFile,
    device: &IdeviceInfo,
    provider: &dyn IdeviceProvider,
) -> Result<plist::Value, Report> {
    pairing_file.udid = Some(device.udid.clone());

    let mut lc = LockdownClient::connect(provider)
        .await
        .context("Failed to connect to lockdown")?;

    lc.start_session(&pairing_file)
        .await
        .context("Failed to start lockdown session")?;

    lc.set_value(
        "EnableWifiDebugging",
        true.into(),
        Some("com.apple.mobile.wireless_lockdown"),
    )
    .await
    .context("Failed to enable wifi debugging")?;

    Ok(plist::Value::from_reader_xml(std::io::Cursor::new(
        pairing_file
            .serialize()
            .context("Failed to serialize pairing file")?,
    ))
    .context("Failed to parse pairing file as plist")?)
}

async fn generate_rppairing_plist(
    provider: &dyn IdeviceProvider,
    storage: &dyn SideloadingStorage,
    udid: &str,
) -> Result<(plist::Value, Vec<u8>), IdeviceError> {
    let hostname =
        host_label(storage, udid).map_err(|e| IdeviceError::InternalError(e.to_string()))?;
    let bytes = generate_rppairing(provider, &hostname).await?.to_bytes();
    let plist = plist::Value::from_reader_xml(std::io::Cursor::new(&bytes))
        .map_err(|e| IdeviceError::InternalError(format!("Invalid RPPairing plist: {}", e)))?;
    Ok((plist, bytes))
}

async fn generate_rppairing(
    provider: &dyn IdeviceProvider,
    hostname: &str,
) -> Result<RpPairingFile, IdeviceError> {
    let service = RemotePairingLockdownService::connect(provider).await?;
    let mut client = service.into_client(hostname).expect("no socket");

    let mut pairing_file = RpPairingFile::generate(hostname);
    client
        .connect(&mut pairing_file, async || "000000".to_string())
        .await?;

    Ok(pairing_file)
}

fn parse_version_component(segment: Option<&str>) -> u32 {
    segment
        .and_then(|s| {
            let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
            if digits.is_empty() {
                None
            } else {
                digits.parse().ok()
            }
        })
        .unwrap_or(0)
}

pub async fn pairing_file(
    storage: &dyn SideloadingStorage,
    pairing: PairingFile,
    device: &dyn IdeviceProvider,
    device_info: &IdeviceInfo,
    include_rppairing: bool,
    include_lockdown: bool,
) -> Result<Vec<u8>, Report> {
    if !include_lockdown && !include_rppairing {
        bail!("At least one of include_lockdown or include_rppairing must be true");
    }
    let lockdown_plist = generate_lockdown_plist(pairing, device_info, device).await?;

    // rppairing is 17.4+
    if !include_rppairing || is_ios_version_below(device_info.version.as_str(), 17, 4) {
        let lockdown_dict = lockdown_plist
            .as_dictionary()
            .cloned()
            .ok_or_else(|| report!("Lockdown plist was not a dictionary"))?;
        return Ok(plist_to_xml_bytes(&lockdown_dict));
    }

    let cache_key = format!("rppairing_file_{}", device_info.udid);

    let cached_rppairing = storage
        .retrieve_data(&cache_key)
        .context("Failed to get RPPairing from storage")?;

    let rppairing_plist = if let Some(cached) = cached_rppairing {
        match plist::Value::from_reader_xml(std::io::Cursor::new(&cached)) {
            Ok(plist) => plist,
            Err(e) => {
                warn!(
                    "Cached RPPairing is invalid for device {}, regenerating: {}",
                    device_info.name, e
                );

                let (generated_plist, generated_bytes) =
                    generate_rppairing_plist(device, storage, &device_info.udid).await?;

                storage
                    .store_data(&cache_key, &generated_bytes)
                    .context("Failed to store RPPairing")?;

                generated_plist
            }
        }
    } else {
        info!("Generating new RPPairing for device {}", device_info.name);

        let (generated_plist, generated_bytes) =
            generate_rppairing_plist(device, storage, &device_info.udid).await?;

        storage
            .store_data(&cache_key, &generated_bytes)
            .context("Failed to store RPPairing")?;

        generated_plist
    };

    let pairing_plist = if include_lockdown {
        &plist!(dict {
            :< lockdown_plist,
            :< rppairing_plist,
        })
    } else {
        rppairing_plist
            .as_dictionary()
            .ok_or_report()
            .context("Rppairing was not dictionary")?
    };

    Ok(plist_to_xml_bytes(&pairing_plist))
}

fn is_ios_version_below(version: &str, target_major: u32, target_minor: u32) -> bool {
    let mut parts = version.split('.');
    let major = parse_version_component(parts.next());
    let minor = parse_version_component(parts.next());
    (major, minor) < (target_major, target_minor)
}

fn new_host_label() -> String {
    let id = uuid::Uuid::new_v4().simple().to_string();
    format!("iloader-{}", &id[..6])
}

fn host_label_key(udid: &str) -> String {
    format!("rppairing_host_label_{udid}")
}

pub fn host_label(storage: &dyn SideloadingStorage, udid: &str) -> Result<String, Report> {
    let key = host_label_key(udid);
    if let Some(value) = storage
        .retrieve_data(&key)
        .context("Failed to get pairing hostname from storage")?
    {
        return Ok(String::from_utf8(value).context("Stored pairing hostname is invalid")?);
    }

    let hostname = new_host_label();
    storage
        .store_data(&key, hostname.as_bytes())
        .context("Failed to store pairing hostname")?;
    Ok(hostname)
}
