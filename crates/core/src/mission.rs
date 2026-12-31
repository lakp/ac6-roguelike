//! Mission progress, which each mission reports through its own block of event flags.
//!
//! A mission's flags start at 2,100,000,000 + 10,000 x its `mstID`. The last four digits
//! are the ID of the script event that sets the flag, and events 5400-5499 are shared by
//! all missions. Arena fights do not use them.
//!
//! These flags only report: setting them does not make a mission end.

const FIRST: u32 = 2_100_000_000;
const PER_MISSION: u32 = 10_000;

/// Name of a flag from the shared range.
pub fn label(flag: u32) -> Option<&'static str> {
    if flag < FIRST {
        return None;
    }
    Some(match flag % PER_MISSION {
        5401 => "mission: started",
        5402 => "mission: in-mission part over",
        5403 => "mission: result success",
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_only_mission_flags() {
        assert_eq!(label(2_102_605_414), Some("mission: FAILED"));
        assert!(label(5402).is_none() && label(2_101_402_000).is_none());
    }
}
