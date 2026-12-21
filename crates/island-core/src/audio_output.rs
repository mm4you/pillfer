use crate::BtDeviceBattery;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputKind {
    Speakers,
    Headphones,
    Bluetooth,
    Display,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioOutput {
    pub id: String,
    pub name: String,
    pub kind: OutputKind,
    pub container: Option<u128>,
    pub is_default: bool,
}

impl AudioOutput {
    pub fn battery(&self, batteries: &[BtDeviceBattery]) -> Option<u8> {
        if batteries.is_empty() {
            return None;
        }
        if let Some(id) = self.container {
            if let Some(bt) = batteries.iter().find(|bt| bt.container == Some(id)) {
                return Some(bt.percent);
            }
        }
        // Only use an unambiguous name when either driver omits its container ID.
        let name = self.name.to_lowercase();
        let mut matches = batteries.iter().filter(|bt| {
            if self.container.is_some() && bt.container.is_some() {
                return false;
            }
            let key = bt.name.trim().to_lowercase();
            !key.is_empty()
                && key != "bluetooth"
                && (name == key || name.contains(&format!("({key})")))
        });
        let first = matches.next()?;
        matches.next().is_none().then_some(first.percent)
    }
}

#[derive(Default)]
pub struct OutputPanel {
    pub devices: Vec<AudioOutput>,
    pub first: usize,
    revision: u32,
    pub switching: bool,
    pub feedback: Option<(bool, String, f32)>,
}

impl OutputPanel {
    pub const PAGE_SIZE: usize = 2;

    pub fn revision(&self) -> u32 { self.revision }

    // Hit targets can outlive the current inventory during a deferred frame.
    pub fn resolve(&self, index: usize, revision: u32) -> Option<&AudioOutput> {
        if revision != self.revision || self.switching { return None; }
        self.devices.get(index)
    }

    pub fn update(&mut self, devices: Vec<AudioOutput>) {
        if devices == self.devices { return; }
        self.revision = self.revision.wrapping_add(1);
        let old = self.devices.iter().find(|d| d.is_default).map(|d| &d.id);
        let new = devices.iter().find(|d| d.is_default).map(|d| &d.id);
        if old != new || self.first >= devices.len() {
            self.first = devices.iter().position(|d| d.is_default).unwrap_or(0) / Self::PAGE_SIZE
                * Self::PAGE_SIZE;
        }
        self.devices = devices;
    }

    pub fn next_page(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.first += Self::PAGE_SIZE;
        if self.first >= self.devices.len() {
            self.first = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(i: usize) -> AudioOutput {
        AudioOutput {
            id: i.to_string(),
            name: "Headphones (Pods)".into(),
            kind: OutputKind::Headphones,
            container: Some(42),
            is_default: i == 3,
        }
    }

    #[test]
    fn battery_prefers_container_and_skips_ambiguous_names() {
        let mut device = output(1);
        let mut batteries = vec![
            BtDeviceBattery {
                name: "Pods".into(),
                container: Some(18),
                percent: 32,
            },
            BtDeviceBattery {
                name: "Pods".into(),
                container: Some(42),
                percent: 91,
            },
        ];
        assert_eq!(device.battery(&batteries), Some(91));
        device.container = None;
        assert_eq!(device.battery(&batteries), None);
        batteries.pop();
        assert_eq!(device.battery(&batteries), Some(32));
        device.container = Some(42);
        assert_eq!(device.battery(&batteries), None);
    }

    #[test]
    fn stale_hit_cannot_switch_to_a_replacement_device() {
        let mut panel = OutputPanel::default();
        panel.update(vec![output(1), output(2), output(3)]);
        let rendered = panel.revision();
        panel.update(panel.devices.clone());
        assert_eq!(panel.resolve(0, rendered), Some(&output(1)));
        panel.update(vec![output(2), output(3), output(4)]);
        assert!(panel.resolve(0, rendered).is_none());
        let current = panel.revision();
        panel.next_page();
        assert!(panel.resolve(0, current).is_none());
    }

    #[test]
    fn default_page_follows_switch_and_handles_unplug() {
        let mut panel = OutputPanel::default();
        panel.update((0..5).map(output).collect());
        assert_eq!(panel.first, 2);
        panel.next_page();
        assert_eq!(panel.first, 4);
        panel.update((0..5).map(output).collect());
        assert_eq!(panel.first, 4);
        panel.next_page();
        assert_eq!(panel.first, 0);
        panel.next_page();
        panel.update(vec![output(1)]);
        assert_eq!(panel.first, 0);
        panel.update(vec![]);
        panel.next_page();
        assert_eq!(panel.first, 0);
    }
}
