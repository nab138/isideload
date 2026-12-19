use plist::{Dictionary, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeveloperDeviceType {
    Any,
    Ios,
    Tvos,
    Watchos,
}

impl DeveloperDeviceType {
    pub fn url_segment(&self) -> &'static str {
        match self {
            DeveloperDeviceType::Any => "",
            DeveloperDeviceType::Ios | DeveloperDeviceType::Tvos => "ios/",
            DeveloperDeviceType::Watchos => "watchos/",
        }
    }

    pub fn request_fields(&self) -> &'static [(&'static str, &'static str)] {
        match self {
            DeveloperDeviceType::Tvos => &[("DTDK_Platform", "tvos"), ("subPlatform", "tvOS")],
            _ => &[],
        }
    }
}

pub fn dev_request(
    endpoint: &str,
    device_type: impl Into<Option<DeveloperDeviceType>>,
    mut body: Dictionary,
) -> (String, Dictionary) {
    let device_type = device_type.into().unwrap_or(DeveloperDeviceType::Ios);
    for (key, value) in device_type.request_fields() {
        body.insert((*key).to_string(), Value::String((*value).to_string()));
    }
    let url = format!(
        "https://developerservices2.apple.com/services/QH65B2/{}{}.action?clientId=XABBG36SBA",
        device_type.url_segment(),
        endpoint,
    );
    (url, body)
}
