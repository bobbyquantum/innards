//! What can be dragged from the browser onto tracks, clips and racks.

/// A sample by its name in the project's pool or the factory library.
#[derive(Clone, Debug, PartialEq)]
pub struct SamplePayload(pub String);

/// A stock device, optionally with a preset.
#[derive(Clone, Debug, PartialEq)]
pub struct DevicePayload {
    pub id: String,
    pub preset: Option<String>,
}

/// One of a pack: the file, and its number in it.
#[derive(Clone, Debug, PartialEq)]
pub struct OrganPayload(pub std::path::PathBuf, pub usize);

/// A device saved by the user.
#[derive(Clone, Debug, PartialEq)]
pub struct UserDevicePayload(pub std::path::PathBuf);
