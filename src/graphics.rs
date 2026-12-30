//! Which graphics card draws the game, and whether there's a faster one that should.

use taiga_sim::chat::Said;
use wgpu::{Backends, DeviceType};

/// How many letters of a line fit across the smallest window.
const LONGEST: usize = 66;

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Graphics {
    /// What the card is called that's used.
    pub card: String,
    pub missed: Option<Missed>,
}

/// A faster card that isn't used.
#[derive(Clone, Debug, PartialEq)]
pub struct Missed {
    pub name: String,
    pub why: &'static str,
}

/// A card that there is, whether or not it can be used.
#[derive(Clone)]
struct Card {
    name: String,
    kind: DeviceType,
    why: &'static str,
}

impl Graphics {
    pub fn of(instance: &wgpu::Instance, adapter: &wgpu::Adapter) -> Self {
        let used = adapter.get_info();
        if !could_be_faster(used.device_type) {
            return Self { card: used.name, missed: None };
        }
        let listed = pollster::block_on(instance.enumerate_adapters(Backends::all()));
        let listed = listed.iter().map(|adapter| {
            let info = adapter.get_info();
            Card { name: info.name, kind: info.device_type, why: "It can't draw to this window." }
        });
        let missed = faster(used.device_type, listed.chain(plugged_in()));
        Self { card: used.name, missed }
    }

    /// What the main menu says of a faster card, if there is one.
    pub fn warning(&self) -> Vec<String> {
        self.missed.as_ref().map_or_else(Vec::new, |missed| {
            let lines = [
                "The game isn't using your fast graphics card".into(),
                format!("Using: {}", self.card),
                format!("Should be: {}", missed.name),
                missed.why.into(),
            ];
            lines.map(|line| line.chars().take(LONGEST).collect()).to_vec()
        })
    }

    /// The same in the chat, for those who don't come by the main menu.
    pub fn told(&self) -> Option<Said> {
        let missed = self.missed.as_ref()?;
        Some(Said::Event(format!("The game isn't using your fast graphics card, {}, but {}.", missed.name, self.card)))
    }
}

/// How fast a card of this kind is, compared to others.
fn speed(kind: DeviceType) -> u8 {
    match kind {
        DeviceType::DiscreteGpu => 2,
        DeviceType::Cpu => 0,
        _ => 1,
    }
}

/// Not if it isn't known what kind it is: with OpenGL, that can be the fast one.
fn could_be_faster(used: DeviceType) -> bool {
    matches!(used, DeviceType::IntegratedGpu | DeviceType::Cpu)
}

/// The fastest of these cards, if it's faster than the kind that's used. Of those as fast, it's the first.
fn faster(used: DeviceType, cards: impl Iterator<Item = Card>) -> Option<Missed> {
    let fastest = cards.min_by_key(|card| std::cmp::Reverse(speed(card.kind)))?;
    let is_faster = could_be_faster(used) && speed(fastest.kind) > speed(used);
    is_faster.then_some(Missed { name: fastest.name, why: fastest.why })
}

/// The cards in the computer, also those without a driver that works, which nothing else tells of. Windows lists those
/// itself, and Macs have none.
#[cfg(not(target_os = "linux"))]
fn plugged_in() -> Vec<Card> {
    Vec::new()
}

#[cfg(target_os = "linux")]
fn plugged_in() -> Vec<Card> {
    use std::fs::read_to_string;
    let Ok(devices) = std::fs::read_dir("/sys/bus/pci/devices") else { return Vec::new() };
    let ids = ["/usr/share/misc/pci.ids", "/usr/share/hwdata/pci.ids"]
        .iter()
        .find_map(|path| std::fs::read(path).ok())
        .unwrap_or_default();
    let ids = String::from_utf8_lossy(&ids);
    devices
        .flatten()
        .filter_map(|device| {
            let read =
                |file| Some(read_to_string(device.path().join(file)).ok()?.trim().trim_start_matches("0x").into());
            let (class, vendor, id): (String, String, String) = (read("class")?, read("vendor")?, read("device")?);
            // Displays.
            if !class.starts_with("03") {
                return None;
            }
            let driver = std::fs::read_link(device.path().join("driver")).ok();
            let why = why(driver.as_deref().and_then(|driver| driver.file_name()?.to_str()))?;
            card(&ids, &vendor, &id, why)
        })
        .collect()
}

/// Why a card with this driver in Linux isn't listed, or nothing if it's kept for a virtual machine.
#[cfg(any(target_os = "linux", test))]
fn why(driver: Option<&str>) -> Option<&'static str> {
    match driver {
        Some("vfio-pci" | "pci-stub") => None,
        Some(_) => Some("It has a driver, but the game can't find it through that."),
        None => Some("It has no driver."),
    }
}

/// By the numbers of who made it and what it is. `ids` is what those are called.
#[cfg(any(target_os = "linux", test))]
fn card(ids: &str, vendor: &str, id: &str, why: &'static str) -> Option<Card> {
    // Of the others, it isn't known if they're fast. They share a driver with the slow ones, so they're rarely missed.
    let (maker, kind) = match vendor {
        "10de" if is_recent(u16::from_str_radix(id, 16).ok()?) => ("NVIDIA", DeviceType::DiscreteGpu),
        "1002" => ("AMD", DeviceType::IntegratedGpu),
        "8086" => ("Intel", DeviceType::IntegratedGpu),
        _ => return None,
    };
    let model = ids
        .lines()
        .skip_while(|line| !line.starts_with(vendor))
        .skip(1)
        .take_while(|line| line.starts_with(['\t', '#']))
        .find_map(|line| line.strip_prefix('\t')?.strip_prefix(id))
        .map_or("graphics card", str::trim);
    // The chip, and then what it's sold as.
    let model = model.split_once('[').map_or(model, |(_, sold_as)| sold_as.trim_end_matches(']'));
    Some(Card { name: format!("{maker} {model}"), kind, why })
}

/// Whether an NVIDIA card is of 2012 or later, by its number. The game can't use those before, whatever the driver: they
/// have no Vulkan.
#[cfg(any(target_os = "linux", test))]
fn is_recent(id: u16) -> bool {
    matches!(id, 0x0fc0..=0x103f | 0x1180..=0x11ff | 0x1280..)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hud::{LETTER, SMALLEST};

    const IDS: &str = "# List
1002  Advanced Micro Devices, Inc. [AMD/ATI]
\t25ac  Another
10de  NVIDIA Corporation
\t0020  NV4 [Riva TNT]
\t\t1043 25ac  Of someone else
\t25ac  GA107BM / GN20-P0-R-K2 [GeForce RTX 3050 6GB Laptop GPU]
8086  Intel Corporation
\ta7a0  Raptor Lake-P [Iris Xe Graphics]
";

    fn missed(used: DeviceType, there: &[(&str, DeviceType)]) -> Option<String> {
        let cards = there.iter().map(|&(name, kind)| Card { name: name.into(), kind, why: "" });
        faster(used, cards).map(|missed| missed.name)
    }

    #[test]
    fn it_tells_only_of_a_faster_card() {
        use DeviceType::{Cpu, DiscreteGpu, IntegratedGpu, Other};
        let both = [("Iris", IntegratedGpu), ("RTX", DiscreteGpu), ("RTX without a driver", DiscreteGpu)];
        assert_eq!(missed(IntegratedGpu, &both), Some("RTX".into()));
        assert_eq!(missed(DiscreteGpu, &both), None);
        assert_eq!(missed(IntegratedGpu, &both[..1]), None);
        assert_eq!(missed(Cpu, &both[..1]), Some("Iris".into()));
        assert_eq!(missed(Cpu, &[("llvmpipe", Cpu)]), None);
        assert_eq!(missed(Other, &both), None, "that may be the fast one");
        assert_eq!(missed(IntegratedGpu, &[]), None);
    }

    #[test]
    fn only_nvidia_cards_that_have_vulkan_are_missed() {
        // The GeForce 210, GT 540M, GT 610 and GTX 560, and then the GT 640, GTX 680, GT 710 and RTX 3050.
        assert!([0x0a65, 0x0df4, 0x104a, 0x1201].iter().all(|&id| !is_recent(id)));
        assert!([0x0fc1, 0x1180, 0x128b, 0x25ac].iter().all(|&id| is_recent(id)));
    }

    #[test]
    fn a_card_that_is_kept_for_a_virtual_machine_is_not_missed() {
        assert_eq!(why(Some("vfio-pci")), None);
        assert!(why(None).is_some() && why(Some("nvidia")).is_some() && why(None) != why(Some("nvidia")));
    }

    #[test]
    fn the_warning_fits() {
        let missed = Missed { name: "N".repeat(100), why: "" };
        let warning = Graphics { card: "C".repeat(100), missed: Some(missed) }.warning();
        assert!(warning.iter().all(|line| (line.len() + 2) as f32 * LETTER <= SMALLEST.0 as f32));
        assert!(Graphics::default().warning().is_empty());
    }

    #[test]
    fn cards_without_a_driver_have_names() {
        let named = |ids, vendor, id| card(ids, vendor, id, "").map(|card| card.name);
        assert_eq!(named(IDS, "10de", "25ac"), Some("NVIDIA GeForce RTX 3050 6GB Laptop GPU".into()));
        assert_eq!(named(IDS, "8086", "a7a0"), Some("Intel Iris Xe Graphics".into()));
        assert_eq!(named(IDS, "10de", "ffff"), Some("NVIDIA graphics card".into()));
        assert_eq!(named("", "10de", "25ac"), Some("NVIDIA graphics card".into()));
        assert_eq!(named(IDS, "10de", "0020"), None, "the game can't use it");
        assert_eq!(named(IDS, "1af4", "1050"), None, "it's a virtual machine's");
    }
}
