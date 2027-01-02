//! The speakers and headphones that music can come out of.

use std::sync::{
    Mutex, MutexGuard, PoisonError,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

use rodio::cpal::{
    self, Device,
    traits::{DeviceTrait, HostTrait},
};

#[cfg(target_os = "macos")]
use super::mac_audio;

/// On Linux, the names that programs get are not meant for people, and the system lets them choose
/// for each app.
pub const CAN_PICK_OUTPUT: bool = !cfg!(target_os = "linux");

/// The name of what the person picked. Without one, music plays wherever the computer plays sound.
static PICK: Mutex<Option<String>> = Mutex::new(None);
/// Counts how often something else was picked.
static PICKS: AtomicU64 = AtomicU64::new(0);

/// Whether music pauses instead of following the computer to another device.
static PAUSES: AtomicBool = AtomicBool::new(false);

pub fn set_pause_on_change(pauses: bool) {
    PAUSES.store(pauses, Ordering::Relaxed);
}

pub(super) fn pauses_on_change() -> bool {
    PAUSES.load(Ordering::Relaxed)
}

/// Music that plays moves there at once. While it is not connected, the computer's own choice is
/// used.
pub fn set_output(name: Option<&str>) {
    let mut pick = pick();
    if pick.as_deref() != name {
        *pick = name.map(str::to_owned);
        pick_again();
    }
}

/// Has music that plays move to where it belongs now.
pub(super) fn pick_again() {
    PICKS.fetch_add(1, Ordering::Relaxed);
}

pub(super) fn picks() -> u64 {
    PICKS.load(Ordering::Relaxed)
}

fn pick() -> MutexGuard<'static, Option<String>> {
    PICK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What is connected right now, by name.
pub fn outputs() -> Vec<String> {
    named().into_iter().map(|(name, _)| name).collect()
}

/// The name of what the computer plays sound on.
pub fn default_output() -> Option<String> {
    cpal::default_host().default_output_device()?.name().ok()
}

/// The name of the device that music belongs on right now, unless speakers are linked.
pub(super) fn place() -> Option<String> {
    match pick().clone() {
        Some(pick) if outputs().contains(&pick) => Some(pick),
        _ => default_output(),
    }
}

pub(super) fn is_picked(name: &str) -> bool {
    pick().as_deref() == Some(name)
}

/// Finds the one with this name, or else whatever the computer uses.
pub(super) fn find(name: Option<&str>) -> Option<Device> {
    if CAN_PICK_OUTPUT
        && let Some(name) = name
        // The computer's own choice would turn into another one when it is unplugged.
        && let Some(device) = find_exactly(name)
    {
        return Some(device);
    }
    cpal::default_host().default_output_device()
}

pub(super) fn find_exactly(name: &str) -> Option<Device> {
    let (_, device) = named().into_iter().find(|(other, _)| other == name)?;
    Some(device)
}

/// How long the speaker says that sound takes to come out of it, in milliseconds. It is not always
/// right, and only the Mac tells.
pub(super) fn reported_delay(name: &str) -> f32 {
    #[cfg(target_os = "macos")]
    return known(name).map_or(0., |output| output.delay);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = name;
        0.
    }
}

/// Whether nothing would be heard of it. Only the Mac tells.
pub(super) fn is_muted(name: &str) -> bool {
    #[cfg(target_os = "macos")]
    return known(name).is_some_and(|output| output.is_muted);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = name;
        false
    }
}

/// Whether it is part of the computer. Only the Mac tells.
pub fn is_built_in(name: &str) -> bool {
    #[cfg(target_os = "macos")]
    return known(name).is_some_and(|output| output.is_built_in);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = name;
        false
    }
}

/// How loud the speaker itself is, from 0 to 1. Without one, it cannot be changed. For now, that only
/// works on the Mac.
pub fn own_volume(name: &str) -> Option<f32> {
    #[cfg(target_os = "macos")]
    return known(name)?.volume;
    #[cfg(not(target_os = "macos"))]
    {
        let _ = name;
        None
    }
}

/// Changes how loud the speaker itself is, which other apps hear too.
pub fn set_own_volume(name: &str, volume: f32) {
    #[cfg(target_os = "macos")]
    if !known(name).is_some_and(|output| output.set_volume(volume)) {
        log::warn!("Could not change the volume of {name}");
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (name, volume);
}

#[cfg(target_os = "macos")]
fn known(name: &str) -> Option<mac_audio::Output> {
    let outputs = mac_audio::outputs();
    let names = tell_apart(outputs.iter().map(|output| output.name.clone()).collect());
    let (_, output) = names
        .iter()
        .zip(outputs)
        .find(|(other, _)| *other == name)?;
    Some(output)
}

fn named() -> Vec<(String, Device)> {
    let devices = match cpal::default_host().output_devices() {
        Ok(devices) => devices,
        Err(error) => {
            log::warn!("Could not look for speakers: {error}");
            return Vec::new();
        }
    };
    let (devices, names): (Vec<_>, Vec<_>) = devices
        .filter_map(|device| {
            let name = device.name().ok()?;
            Some((device, name))
        })
        .unzip();
    tell_apart(names).into_iter().zip(devices).collect()
}

/// Numbers those with the same name, such as two monitors.
fn tell_apart(names: Vec<String>) -> Vec<String> {
    let number = |ix: usize| {
        names[..=ix]
            .iter()
            .filter(|name| **name == names[ix])
            .count()
    };
    let numbers: Vec<_> = (0..names.len()).map(number).collect();
    let numbered = names.into_iter().zip(numbers);
    numbered
        .map(|(name, number)| match number {
            1 => name,
            _ => format!("{name} ({number})"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_name_is_told_apart() {
        let names = ["Monitor", "Speakers", "Monitor", "Monitor"].map(String::from);
        let expected = ["Monitor", "Speakers", "Monitor (2)", "Monitor (3)"];
        assert_eq!(tell_apart(names.into()), expected);
    }

    #[test]
    fn picking_the_same_again_changes_nothing() {
        set_output(Some("Speakers that nobody has"));
        let picks = super::picks();
        set_output(Some("Speakers that nobody has"));
        assert_eq!(super::picks(), picks);
        set_output(None);
        assert_eq!(super::picks(), picks + 1);
    }
}
