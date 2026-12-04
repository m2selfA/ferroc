//! Target-local file mtime selection. Never an IO, clock, or publication authority.
use anyhow::{Context, Result, ensure};
use std::{
    fs::{File, FileTimes},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Local policy repeated by both catalog confirmations, never inferred from the OS.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(
    tag = "mode",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum FileMtimePolicy {
    Exact,
    RoundDown { quantum_ns: u32 },
}
impl FileMtimePolicy {
    pub(super) fn select(self, ns: i64) -> Result<FileMtime> {
        match self {
            Self::Exact => Ok(FileMtime::exact(ns)),
            Self::RoundDown { quantum_ns } => FileMtime::round_down(ns, quantum_ns),
        }
    }
}

/// One selected Unix timestamp in signed nanoseconds. The target must read
/// back exactly this value; the filesystem is not allowed an implicit tolerance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileMtime(i64);

pub(super) fn unix_nanos(time: SystemTime) -> i128 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_nanos() as i128,
        Err(e) => -(e.duration().as_nanos() as i128),
    }
}
impl FileMtime {
    pub fn exact(unix_ns: i64) -> Self {
        Self(unix_ns)
    }

    /// Explicitly select the lower epoch-aligned tick. The caller supplies the
    /// approved quantum (1 ns to 2 s), not an OS/filesystem guess. An unrepresentable
    /// selected tick still fails during readback.
    pub fn round_down(unix_ns: i64, quantum_ns: u32) -> Result<Self> {
        ensure!(
            (1..=2_000_000_000).contains(&quantum_ns),
            "mtime quantum outside 1ns..2s"
        );
        let selected = unix_ns
            .checked_sub(unix_ns.rem_euclid(i64::from(quantum_ns)))
            .context("rounded mtime outside signed nanosecond range")?;
        Ok(Self(selected))
    }

    pub fn selected_ns(self) -> i64 {
        self.0
    }

    fn system_time(self) -> Result<SystemTime> {
        let magnitude = Duration::from_nanos(self.0.unsigned_abs());
        if self.0 < 0 {
            UNIX_EPOCH.checked_sub(magnitude)
        } else {
            UNIX_EPOCH.checked_add(magnitude)
        }
        .context("selected mtime is outside target time range")
    }

    pub(super) fn apply(self, file: &File) -> Result<()> {
        let requested = self.system_time()?;
        // Converting the request can itself lose precision before it reaches the OS.
        ensure!(
            unix_nanos(requested) == i128::from(self.0),
            "selected mtime cannot be represented exactly by target SystemTime"
        );
        file.set_times(FileTimes::new().set_modified(requested))
            .context("could not set selected mtime on original stage")
    }

    pub(super) fn verify(self, file: &File) -> Result<()> {
        let observed = file.metadata()?.modified()?;
        ensure!(
            unix_nanos(observed) == i128::from(self.0),
            "target mtime readback differs from the selected timestamp"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_floor_is_epoch_aligned_and_limit_checked() {
        assert_eq!(FileMtime::round_down(103, 100).unwrap().selected_ns(), 100);
        assert_eq!(FileMtime::round_down(-1, 100).unwrap().selected_ns(), -100);
        assert_eq!(
            FileMtime::round_down(-100, 100).unwrap().selected_ns(),
            -100
        );
        assert_eq!(
            FileMtime::round_down(i64::MIN, 1).unwrap().selected_ns(),
            i64::MIN
        );
        assert!(FileMtime::round_down(i64::MIN, 100).is_err());
        assert!(FileMtime::round_down(0, 0).is_err());
        assert!(FileMtime::round_down(0, 2_000_000_001).is_err());
    }
}
