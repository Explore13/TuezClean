//! Volume capacity as macOS reports it in Finder and About This Mac.
//!
//! "Available" uses `NSURLVolumeAvailableCapacityForImportantUsageKey`, which
//! includes purgeable space macOS frees on demand. A plain `statfs` would
//! under-report free space.

use std::path::Path;

use objc2::rc::Retained;
use objc2_foundation::{
    NSArray, NSNumber, NSString, NSURL, NSURLResourceKey,
    NSURLVolumeAvailableCapacityForImportantUsageKey, NSURLVolumeTotalCapacityKey,
};
use serde::Serialize;

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VolumeUsage {
    pub total_bytes: u64,
    pub available_bytes: u64,
}

pub fn volume_usage(path: &Path) -> AppResult<VolumeUsage> {
    let path_str = path
        .to_str()
        .ok_or_else(|| AppError::Volume("path is not valid UTF-8".into()))?;
    let url = NSURL::fileURLWithPath(&NSString::from_str(path_str));

    // SAFETY: these are immutable `NSString` constants exported by Foundation; reading them has no side effects.
    #[allow(unsafe_code)]
    let (total_key, available_key): (&NSURLResourceKey, &NSURLResourceKey) = unsafe {
        (
            NSURLVolumeTotalCapacityKey,
            NSURLVolumeAvailableCapacityForImportantUsageKey,
        )
    };

    let keys = NSArray::from_slice(&[total_key, available_key]);
    let values = url
        .resourceValuesForKeys_error(&keys)
        .map_err(|err| AppError::Volume(err.localizedDescription().to_string()))?;

    let number = |key: &NSURLResourceKey| -> AppResult<u64> {
        let value = values
            .objectForKey(key)
            .ok_or_else(|| AppError::Volume(format!("{key} missing")))?;
        let number: Retained<NSNumber> = value
            .downcast::<NSNumber>()
            .map_err(|_| AppError::Volume(format!("{key} is not a number")))?;
        u64::try_from(number.longLongValue())
            .map_err(|_| AppError::Volume(format!("{key} is negative")))
    };

    Ok(VolumeUsage {
        total_bytes: number(total_key)?,
        available_bytes: number(available_key)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_capacity_of_a_real_volume() {
        // Read-only query of the temp directory's volume; changes nothing.
        let dir = tempfile::tempdir().unwrap();
        let usage = volume_usage(dir.path()).unwrap();
        assert!(usage.total_bytes > 0);
        assert!(usage.available_bytes <= usage.total_bytes);
    }

    #[test]
    fn missing_path_is_an_error_not_a_crash() {
        assert!(volume_usage(Path::new("/definitely/not/here/tuezclean")).is_err());
    }
}
