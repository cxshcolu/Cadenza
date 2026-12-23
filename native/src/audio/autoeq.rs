// curated AutoEq-inspired headphone target profiles mapped to Cadenza's 6-band equalizer
// bands correspond to [60 Hz, 230 Hz, 910 Hz, 3.6 kHz, 7.5 kHz, 14 kHz]

#[derive(Clone, Copy, Debug)]
pub struct AutoEqProfile {
    pub id: &'static str,
    pub name: &'static str,
    pub kind: &'static str,
    pub gains: [f32; 6],
}

pub const AUTOEQ_PROFILES: &[AutoEqProfile] = &[
    AutoEqProfile { id: "hd600", name: "Sennheiser HD 600", kind: "Open-back", gains: [2.5, 0.5, -0.5, 0.0, 1.0, 2.0] },
    AutoEqProfile { id: "hd650", name: "Sennheiser HD 650", kind: "Open-back", gains: [3.0, 0.0, -0.5, 0.5, 1.5, 2.5] },
    AutoEqProfile { id: "hd6xx", name: "Drop HD 6XX", kind: "Open-back", gains: [3.0, 0.0, -0.5, 0.5, 1.5, 2.5] },
    AutoEqProfile { id: "xm4", name: "Sony WH-1000XM4", kind: "ANC Over-ear", gains: [-3.5, -2.5, 1.5, 2.5, 1.5, 1.0] },
    AutoEqProfile { id: "xm5", name: "Sony WH-1000XM5", kind: "ANC Over-ear", gains: [-2.0, -1.5, 1.0, 2.0, 1.5, 0.5] },
    AutoEqProfile { id: "airpods-pro2", name: "AirPods Pro 2", kind: "TWS IEM", gains: [-0.5, -0.5, 0.5, 1.0, 0.0, 1.5] },
    AutoEqProfile { id: "airpods-max", name: "AirPods Max", kind: "ANC Over-ear", gains: [-1.0, 0.0, 0.5, 1.5, -1.0, 2.0] },
    AutoEqProfile { id: "dt770", name: "Beyerdynamic DT 770", kind: "Closed-back", gains: [0.5, -1.0, 1.0, 1.5, -3.5, -2.0] },
    AutoEqProfile { id: "dt990", name: "Beyerdynamic DT 990", kind: "Open-back", gains: [1.5, -1.0, 1.0, 1.0, -4.0, -2.5] },
    AutoEqProfile { id: "m50x", name: "Audio-Technica M50x", kind: "Closed-back", gains: [-2.0, -1.0, 1.5, 1.0, -2.0, -1.0] },
    AutoEqProfile { id: "sundara", name: "HIFIMAN Sundara", kind: "Planar Open", gains: [3.5, 0.5, -0.5, 1.0, -1.0, 1.0] },
    AutoEqProfile { id: "moondrop-aria", name: "Moondrop Aria", kind: "IEM", gains: [-0.5, -0.5, 0.5, 0.5, -0.5, 1.0] },
];

pub fn find_by_id(id: &str) -> Option<&'static AutoEqProfile> {
    AUTOEQ_PROFILES.iter().find(|p| p.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autoeq_profiles_are_bounded_and_unique() {
        let mut seen = std::collections::HashSet::new();
        for p in AUTOEQ_PROFILES {
            assert!(seen.insert(p.id), "duplicate id {}", p.id);
            assert!(p.gains.iter().all(|g| g.abs() <= 12.0));
        }
    }
}
