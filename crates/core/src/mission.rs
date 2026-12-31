//! Mission progress, which each mission reports through its own block of event flags.
//!
//! A mission's flags start at 2,100,000,000 + 10,000 x its `mstID`. The last four digits
//! are the ID of the script event that sets the flag when it ends. A state machine starts
//! the events and moves the mission on when certain ones have ended. It does not look at the
//! flags: setting them by hand changes nothing.

use crate::flags::Snapshot;

const FIRST: u32 = 2_100_000_000;
const PER_MISSION: u32 = 10_000;

const STARTED: u32 = 5401;
const OBJECTIVE_MET: u32 = 5402;
const WON: u32 = 5403;

/// Name of a flag from the shared range.
pub fn label(flag: u32) -> Option<&'static str> {
    if flag < FIRST {
        return None;
    }
    Some(match flag % PER_MISSION {
        STARTED => "mission: started",
        OBJECTIVE_MET => "mission: in-mission part over",
        WON => "mission: result success",
        5404 => "mission: success debriefing over",
        5405 => "mission: success ending over",
        5413 => "mission: result failure",
        5414 => "mission: FAILED",
        5415 => "mission: failure ending over",
        5424 => "mission: success screen",
        5425 => "mission: failure screen",
        _ => return None,
    })
}

/// The events that ended on the way to a win, by the mission's `mstID`. From recorded wins.
#[rustfmt::skip]
const PATHS: [(u32, &str); 6] = [
    // Destroy the Weaponized Mining Ship
    (140, "2000-2001, 2003, 2010-2014, 2016, 2018, 2020-2022, 2024, 2026-2027, 2030, 2034-2035, 2055, \
         2060-2061, 2072-2073, 2075-2077, 2083-2088, 2094-2095, 2100-2101, 2104, 2106-2108, 2110-2112, \
         2114-2115, 2120, 2132-2133, 2139-2140, 2150, 2170-2173, 2175-2180, 2185-2186, 2190-2200, 2205-2207, \
         2210, 2220, 2226-2227, 2235-2236, 2240-2241, 2250, 2260, 2270, 2280, 2290, 2300, 2330, 2340, 2350, \
         2360, 2370, 2380, 2445, 2450-2452, 2460, 2471, 2480, 2485, 2600-2604, 2610, 2615, 2620, 2625, 2630, \
         2640, 2650, 2660, 2680-2681, 2685, 2690, 2693, 2695, 2702-2703, 2710, 2723-2726, 2730-2733, 2750, \
         2760, 2770, 2779, 2781, 2806, 2812, 2816, 2830, 2833, 2835-2837, 2840-2842, 2844-2845, 2848-2849, \
         2900, 2905, 2910, 2915, 2920, 2947, 2949-2950, 2960, 3013, 3020, 3025, 3030-3032, 3035-3036, 3048, \
         3072-3073, 3075, 3080-3082, 3084-3085, 3090-3091, 3100, 3102-3103, 3108, 3110-3112, 3116, 3121, \
         3150-3153, 3157"),
    // Operation Wallclimber
    (250, "2000-2004, 2008-2010, 2012, 2015-2016, 2020-2022, 2051, 2060, 2099, 2101, 2103, 2200-2208, 2211, \
         2220-2221, 2230-2231, 2250-2253, 2260-2261, 2263, 2700, 2705, 2710, 2715, 2720, 2725-2726, 2730, \
         2735-2736, 2740, 2745-2746, 2750, 2752-2754, 2760-2761, 2770-2771, 2780-2781, 2783, 2800-2802, 2820, \
         2830-2833, 2840-2843, 2906, 3003-3004, 3400, 3403, 3450, 3452, 3700-3702, 3706, 3714-3715, 3718, \
         3724-3728, 3811-3813, 3817-3820, 3823-3824, 3831-3833, 3837-3840, 3843-3844"),
    // Attack the Watchpoint
    (260, "2200, 2305-2307, 2310, 2316-2317, 2400, 2404-2405, 2600, 2604, 2610-2611, 2800-2804, 2806-2807, \
         2809, 2811-2815, 2817, 2829-2830, 2833-2838, 2900, 2902, 2904-2906, 2910, 2914-2920, 2923-2928, \
         2930, 2935, 2940, 2950, 2960, 2970, 3000, 3101-3103, 3200, 3300-3302, 3400, 3501, 3630, 3700, \
         3702-3704, 3800-3803, 3900"),
    // Retrieve Combat Logs
    (350, "2034, 2200-2201, 2300-2301, 2303-2306, 2310-2313, 2501-2508, 2900-2903, 2906, 3000-3001, 3010, \
         3020-3021, 3200-3207, 3250-3257, 3300-3302, 3500-3501, 3600, 3602-3604, 3700-3701, 3711-3718, \
         3800-3812, 3820-3829, 3837-3843, 3950"),
    // Investigate BAWS Arsenal No. 2
    (360, "2200-2201, 2210-2211, 2300, 2310, 2315, 2320, 2330, 2400, 2500, 2510, 2520, 2530, 2540-2541, \
         2990-2991, 3000, 3100-3101, 3120-3121, 3140, 3200, 3210, 3220, 3400-3401, 3410, 3705, 3710, \
         3720-3722, 3730, 3750, 3800, 3810-3812, 3900-3906, 3909-3910, 3914, 3916-3918, 3922, 3927-3930, \
         3932-3937, 3939-3944, 3949-3953, 3955-3956"),
    // Infiltrate Grid 086
    (370, "2210-2216, 2218, 2230, 2250-2254, 2256-2258, 2300, 2310, 2350-2351, 2360, 2380-2381, 2385, 2414, \
         2451-2453, 2466-2468, 2470, 2480-2483, 2492-2496, 2498, 2500, 2510-2511, 2520-2524, 2526-2528, \
         2530-2532, 2545, 2547, 2550-2554, 2560-2561, 2570-2571, 2580-2581, 2583, 2600-2613, 2615, 2620-2623, \
         2625, 2646-2650, 2666, 2670, 2750-2752, 2760"),
];

/// First flag of the mission in which the player has control.
pub fn running(flags: &Snapshot) -> Option<u32> {
    flags
        .set_flags()
        .into_iter()
        .filter(|f| *f >= FIRST && f % PER_MISSION == STARTED)
        .map(|f| f - STARTED)
        .find(|base| !flags.is_set(base + OBJECTIVE_MET))
}

/// The events to hurry along to win a mission.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Path {
    Recorded(Vec<(u32, u32)>),
    /// Not won while recording, so every event might matter.
    Unknown,
}

impl Path {
    /// `base` is the mission's first flag.
    pub fn of(base: u32) -> Self {
        let mst_id = (base - FIRST) / PER_MISSION;
        let Some((_, events)) = PATHS.iter().find(|p| p.0 == mst_id) else {
            return Self::Unknown;
        };
        let range = |r: &str| {
            let (first, last) = r.split_once('-').unwrap_or((r, r));
            Some((first.parse().ok()?, last.parse().ok()?))
        };
        Self::Recorded(events.split(", ").filter_map(range).collect())
    }

    pub fn contains(&self, event: u32) -> bool {
        match self {
            Self::Recorded(ranges) => ranges.iter().any(|(first, last)| (*first..=*last).contains(&event)),
            Self::Unknown => true,
        }
    }
}

/// How far the mission that starts at flag `base` has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Left,
    Running,
    ObjectiveMet,
    Won,
}

pub fn progress(flags: &Snapshot, base: u32) -> Progress {
    let on = |event| flags.is_set(base + event);
    match (on(STARTED), on(OBJECTIVE_MET), on(WON)) {
        (false, _, _) => Progress::Left,
        (_, _, true) => Progress::Won,
        (_, true, _) => Progress::ObjectiveMet,
        _ => Progress::Running,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: u32 = 2_102_600_000;

    #[test]
    fn labels_only_mission_flags() {
        assert_eq!(label(2_102_605_414), Some("mission: FAILED"));
        assert!(label(5402).is_none() && label(2_101_402_000).is_none());
    }

    #[test]
    fn follows_a_mission() {
        let at = |events: &[u32]| {
            let flags = Snapshot::of(&events.iter().map(|e| BASE + e).collect::<Vec<_>>());
            (running(&flags), progress(&flags, BASE))
        };
        assert_eq!(at(&[5300]), (None, Progress::Left), "sortie cutscene");
        assert_eq!(at(&[5401]), (Some(BASE), Progress::Running));
        assert_eq!(at(&[5401, 5402]), (None, Progress::ObjectiveMet));
        assert_eq!(at(&[5401, 5402, 5403]), (None, Progress::Won));
        assert_eq!(running(&Snapshot::of(&[3400, 2_106_002_000])), None, "garage");
    }

    #[test]
    fn paths_parse_completely() {
        for (mst_id, events) in PATHS {
            let Path::Recorded(ranges) = Path::of(FIRST + mst_id * PER_MISSION) else {
                panic!()
            };
            assert_eq!(ranges.len(), events.split(',').count());
            assert!(ranges.iter().all(|r| r.0 <= r.1));
        }
        let path = Path::of(BASE);
        assert!(path.contains(2306) && path.contains(2906) && !path.contains(3640));
        assert_eq!(Path::of(2_101_100_000), Path::Unknown);
    }
}
