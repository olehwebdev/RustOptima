//! The game's own graphics settings, as stored in `cfg/client.cfg`, with
//! three presets. The keys were read from a real client.cfg (December
//! 2026); the screen only offers a setting when its key is in the player's
//! file, so a renamed convar is hidden rather than written blindly.
//!
//! Names and explanations live in the UI's translation files, by id.

use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// How a setting is edited.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Control {
    /// A number from `min` to `max` in steps of `step`.
    Range { min: f64, max: f64, step: f64 },
    /// `True` or `False`.
    Toggle,
    /// One of a few fixed values.
    Choice { options: &'static [&'static str] },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Group {
    Distance,
    Shadows,
    Foliage,
    Water,
    Effects,
}

/// Rough FPS cost of turning a setting up, for the hint next to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Cost {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Preset {
    Competitive,
    Balanced,
    Visual,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphicsSetting {
    pub id: &'static str,
    pub key: &'static str,
    pub group: Group,
    pub control: Control,
    pub cost: Cost,
    /// Values for Competitive, Balanced and Visual, in that order.
    pub presets: [&'static str; 3],
}

impl GraphicsSetting {
    pub fn preset_value(&self, p: Preset) -> &'static str {
        match p {
            Preset::Competitive => self.presets[0],
            Preset::Balanced => self.presets[1],
            Preset::Visual => self.presets[2],
        }
    }

    /// Checks a value from the UI and returns it the way the game writes it.
    pub fn normalize(&self, value: &str) -> Result<String> {
        let bad = || Error::Invalid(format!("{value:?} is not a valid value for {}", self.key));
        match self.control {
            Control::Range { min, max, step } => {
                let v: f64 = value.trim().parse().map_err(|_| bad())?;
                if !v.is_finite() || v < min - 1e-9 || v > max + 1e-9 {
                    return Err(bad());
                }
                Ok(if step >= 1.0 {
                    format!("{}", v.round() as i64)
                } else {
                    // Trim trailing zeros: 0.50 -> "0.5", 1.0 -> "1".
                    let s = format!("{v:.2}");
                    s.trim_end_matches('0').trim_end_matches('.').to_string()
                })
            }
            Control::Toggle => match value.trim().to_ascii_lowercase().as_str() {
                "true" | "1" => Ok("True".into()),
                "false" | "0" => Ok("False".into()),
                _ => Err(bad()),
            },
            Control::Choice { options } => options
                .iter()
                .find(|o| o.eq_ignore_ascii_case(value.trim()))
                .map(|o| o.to_string())
                .ok_or_else(bad),
        }
    }
}

/// Prefix of the history id for a graphics change, followed by the setting id.
pub const HISTORY_PREFIX: &str = "graphics:";

const fn range(min: f64, max: f64, step: f64) -> Control {
    Control::Range { min, max, step }
}

const TOGGLE: Control = Control::Toggle;

pub fn catalog() -> Vec<GraphicsSetting> {
    use Cost::*;
    use Group::*;
    let s = |id, key, group, control, cost, presets| GraphicsSetting {
        id,
        key,
        group,
        control,
        cost,
        presets,
    };
    vec![
        // Distance and detail
        s(
            "draw-distance",
            "graphics.drawdistance",
            Distance,
            range(500.0, 2500.0, 50.0),
            High,
            ["1500", "2000", "2500"],
        ),
        s(
            "lod-bias",
            "graphics.lodbias",
            Distance,
            range(0.25, 5.0, 0.25),
            High,
            ["0.5", "1", "2"],
        ),
        s(
            "mesh-quality",
            "mesh.quality",
            Distance,
            range(0.0, 100.0, 10.0),
            Medium,
            ["0", "50", "100"],
        ),
        s(
            "terrain-quality",
            "terrain.quality",
            Distance,
            range(0.0, 100.0, 10.0),
            Medium,
            ["0", "50", "100"],
        ),
        s(
            "decor-quality",
            "decor.quality",
            Distance,
            range(0.0, 100.0, 10.0),
            Low,
            ["0", "50", "100"],
        ),
        s(
            "anisotropic",
            "graphics.af",
            Distance,
            Control::Choice {
                options: &["1", "2", "4", "8", "16"],
            },
            Low,
            ["1", "4", "16"],
        ),
        s(
            "parallax",
            "graphics.parallax",
            Distance,
            range(0.0, 2.0, 1.0),
            Medium,
            ["0", "1", "2"],
        ),
        // Shadows and light
        s(
            "shadow-quality",
            "graphics.shadowmode",
            Shadows,
            range(0.0, 2.0, 1.0),
            High,
            ["1", "1", "2"],
        ),
        s(
            "shadow-lights",
            "graphics.shadowlights",
            Shadows,
            range(0.0, 2.0, 1.0),
            Medium,
            ["0", "1", "2"],
        ),
        s(
            "contact-shadows",
            "graphics.contactshadows",
            Shadows,
            TOGGLE,
            Medium,
            ["False", "False", "True"],
        ),
        s(
            "aggressive-shadow-lod",
            "graphics.aggressiveshadowlod",
            Shadows,
            TOGGLE,
            Medium,
            ["True", "True", "False"],
        ),
        s(
            "ambient-occlusion",
            "effects.ao",
            Shadows,
            TOGGLE,
            Medium,
            ["False", "False", "True"],
        ),
        // Foliage
        s(
            "tree-quality",
            "tree.quality",
            Foliage,
            range(0.0, 600.0, 10.0),
            High,
            ["50", "200", "400"],
        ),
        s(
            "tree-meshes",
            "tree.meshes",
            Foliage,
            range(10.0, 300.0, 10.0),
            Medium,
            ["50", "100", "200"],
        ),
        s(
            "grass-quality",
            "grass.quality",
            Foliage,
            range(0.0, 100.0, 10.0),
            Medium,
            ["0", "50", "100"],
        ),
        s(
            "grass-displacement",
            "grass.displacement",
            Foliage,
            TOGGLE,
            Low,
            ["False", "True", "True"],
        ),
        // Water
        s(
            "water-quality",
            "water.quality",
            Water,
            range(0.0, 2.0, 1.0),
            Medium,
            ["0", "1", "2"],
        ),
        s(
            "water-reflections",
            "water.reflections",
            Water,
            range(0.0, 2.0, 1.0),
            Medium,
            ["0", "1", "2"],
        ),
        // Effects
        s(
            "particle-quality",
            "particle.quality",
            Effects,
            range(0.0, 100.0, 10.0),
            Low,
            ["0", "50", "100"],
        ),
        s(
            "advanced-weather",
            "graphics.advancedweather",
            Effects,
            TOGGLE,
            Low,
            ["False", "True", "True"],
        ),
        s(
            "bloom",
            "effects.bloom",
            Effects,
            TOGGLE,
            Low,
            ["False", "True", "True"],
        ),
        s(
            "sun-shafts",
            "effects.shafts",
            Effects,
            TOGGLE,
            Low,
            ["False", "False", "True"],
        ),
        s(
            "lens-dirt",
            "effects.lensdirt",
            Effects,
            TOGGLE,
            Low,
            ["False", "False", "True"],
        ),
        s(
            "vignette",
            "effects.vignet",
            Effects,
            TOGGLE,
            Low,
            ["False", "False", "True"],
        ),
        s(
            "sharpen",
            "effects.sharpen",
            Effects,
            TOGGLE,
            Low,
            ["True", "True", "True"],
        ),
    ]
}

pub fn find(id: &str) -> Option<GraphicsSetting> {
    catalog().into_iter().find(|s| s.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_valid_values_and_ids_and_keys_are_unique() {
        let all = catalog();
        for s in &all {
            for v in s.presets {
                assert_eq!(s.normalize(v).unwrap(), v, "{} preset {v}", s.id);
            }
        }
        let mut ids: Vec<_> = all.iter().map(|s| s.id).collect();
        let mut keys: Vec<_> = all.iter().map(|s| s.key).collect();
        ids.sort_unstable();
        ids.dedup();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(ids.len(), all.len());
        assert_eq!(keys.len(), all.len());
    }

    #[test]
    fn values_are_checked_and_written_like_the_game() {
        let draw = find("draw-distance").unwrap();
        assert_eq!(draw.normalize("1500.0").unwrap(), "1500");
        assert!(draw.normalize("5000").is_err());
        assert!(draw.normalize("far").is_err());
        let lod = find("lod-bias").unwrap();
        assert_eq!(lod.normalize("0.50").unwrap(), "0.5");
        assert_eq!(lod.normalize("1.0").unwrap(), "1");
        let ao = find("ambient-occlusion").unwrap();
        assert_eq!(ao.normalize("true").unwrap(), "True");
        assert!(ao.normalize("yes").is_err());
        let af = find("anisotropic").unwrap();
        assert_eq!(af.normalize("8").unwrap(), "8");
        assert!(af.normalize("3").is_err());
    }
}
