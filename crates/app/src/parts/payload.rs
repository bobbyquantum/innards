//! What can be dragged from the browser into other views.

#[derive(Clone, Debug, PartialEq)]
pub struct SamplePayload(pub String);

#[derive(Clone, Debug, PartialEq)]
pub struct DevicePayload {
    pub id: String,
    pub preset: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UserDevicePayload(pub std::path::PathBuf);
