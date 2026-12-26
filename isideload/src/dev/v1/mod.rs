pub mod app_ids;
pub mod capabilities;

pub fn v1_dev_url(endpoint: &str) -> String {
    format!(
        "https://developerservices2.apple.com/services/v1/{}",
        endpoint
    )
}
