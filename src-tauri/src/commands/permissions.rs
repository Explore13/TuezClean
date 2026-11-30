use crate::error::AppResult;
use crate::permissions::{self, AccessStatus};

#[tauri::command]
pub fn get_full_disk_access_status() -> AccessStatus {
    permissions::full_disk_access_status()
}

#[tauri::command]
pub fn open_full_disk_access_settings() -> AppResult<()> {
    permissions::open_full_disk_access_settings()
}
