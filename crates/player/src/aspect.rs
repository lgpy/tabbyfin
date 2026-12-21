//! Engine-specific translation of the core's semantic picture modes.

use serde_json::{Value, json};
use tabbyfin_core::playback::Aspect;

use crate::{Player, Result};

/// The mode Media3's `set_aspect` takes.
pub fn media3_mode(aspect: Aspect) -> &'static str {
    match aspect {
        Aspect::Fit => "fit",
        Aspect::Fill => "fill",
        Aspect::Stretch => "stretch",
        Aspect::Widescreen => "16:9",
        Aspect::Standard => "4:3",
    }
}

/// The mpv properties that make this mode, all of them, so one mode's leftovers don't stay:
/// `panscan` crops to fill, `keepaspect` off stretches, `video-aspect-override` retakes the
/// aspect.
pub fn mpv_properties(aspect: Aspect) -> [(&'static str, Value); 3] {
    let (panscan, keep, ratio) = match aspect {
        Aspect::Fit => (0., true, "no"),
        Aspect::Fill => (1., true, "no"),
        Aspect::Stretch => (0., false, "no"),
        Aspect::Widescreen => (0., true, "16:9"),
        Aspect::Standard => (0., true, "4:3"),
    };
    [
        ("panscan", json!(panscan)),
        ("keepaspect", json!(keep)),
        ("video-aspect-override", json!(ratio)),
    ]
}

/// Sets how the picture fills the window: Media3's own mode, or mpv's properties.
pub async fn apply_aspect(player: &Player, aspect: Aspect) -> Result<()> {
    if player.is_media3() {
        return player.set_aspect(media3_mode(aspect)).await;
    }
    for (name, value) in mpv_properties(aspect) {
        player.set_property(name, value).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tabbyfin_core::playback::Aspect;

    use super::{media3_mode, mpv_properties};

    #[test]
    fn media3_modes_keep_their_surface_and_scaling_names() {
        assert_eq!(Aspect::ALL.map(media3_mode), ["fit", "fill", "stretch", "16:9", "4:3"]);
    }

    #[test]
    fn mpv_modes_set_every_property_so_leftovers_do_not_stay() {
        let names = |aspect: Aspect| mpv_properties(aspect).map(|(name, _)| name);
        assert!(Aspect::ALL.iter().all(|&aspect| names(aspect) == names(Aspect::Fit)));
        let props: Vec<_> = mpv_properties(Aspect::Fill).into_iter().collect();
        assert_eq!(props[0], ("panscan", json!(1.)));
        assert_eq!(mpv_properties(Aspect::Stretch)[1], ("keepaspect", json!(false)));
        assert_eq!(
            mpv_properties(Aspect::Widescreen)[2],
            ("video-aspect-override", json!("16:9"))
        );
    }
}
