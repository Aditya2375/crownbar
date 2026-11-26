use crate::{
    IslandFace, PopupSpec, phone,
    popup::{PanelBuilder, PanelMaterial, PopupAction, Row},
};
use crownbar_integrations::{
    crownlink::{DeviceId, Feature, PhoneDevice, Stream},
    live::{Activity, Glyph, Origin, Presentation},
};

/// What a row of a chip's panel does, past the island, which answers for
/// itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// Start or stop a linked device's camera as this computer's webcam.
    Webcam(DeviceId),
}

/// The panel behind a chip: the activity's expanded island on black glass.
/// A camera's panel also offers every linked device in `phones` that can
/// stand in as the webcam.
pub fn panel(face: &IslandFace, phones: &[PhoneDevice]) -> (PopupSpec, Vec<Option<Target>>) {
    let mut panel = PanelBuilder::new();
    panel.row(Row::Island(IslandFace {
        presentation: Presentation::Compact,
        ..face.clone()
    }));
    if is_camera(&face.activity) {
        camera_sources(&mut panel, phones);
    }
    let (spec, targets) = panel.finish();
    (
        PopupSpec {
            material: PanelMaterial::Island,
            ..spec
        },
        targets,
    )
}

/// The camera in use, or a phone's camera standing in for it.
fn is_camera(activity: &Activity) -> bool {
    matches!(
        (activity.key.origin, activity.glyph),
        (Origin::Capture, Glyph::Camera) | (Origin::Phone, Glyph::Webcam)
    )
}

/// "Camera Source": each linked device whose camera may be used, chosen while
/// it streams here.
fn camera_sources(panel: &mut PanelBuilder<Target>, phones: &[PhoneDevice]) {
    let mut cameras = phone::allowing(phones, Feature::Camera).peekable();
    if cameras.peek().is_none() {
        return;
    }
    phone::section(panel, "Camera Source");
    for device in cameras {
        panel.action(
            phone::item(device, Feature::Camera)
                .detail(WEBCAM_LENS)
                .selected(device.is_streaming(Stream::Camera))
                .row(),
            Target::Webcam(device.id),
        );
    }
}

/// The lens crownlink starts a phone's webcam on.
const WEBCAM_LENS: &str = "Front Camera";

pub fn row(action: PopupAction) -> usize {
    match action {
        PopupAction::Toggle { row, .. }
        | PopupAction::Slide { row, .. }
        | PopupAction::Activate { row } => row,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::phone::fixture::*;
    use crownbar_integrations::live::{ActivityKey, Control};

    fn face(origin: Origin, id: &str, glyph: Glyph, controls: &[Control]) -> IslandFace {
        let key = ActivityKey {
            origin,
            id: Arc::from(id),
        };
        IslandFace {
            activity: Arc::new(
                Activity::new(key, glyph, "Camera").controls(controls.iter().copied()),
            ),
            presentation: Presentation::Compact,
        }
    }

    fn camera() -> IslandFace {
        face(Origin::Capture, "camera", Glyph::Camera, &[])
    }

    #[test]
    fn the_panel_is_the_island_on_black_glass() {
        let (spec, _) = panel(&camera(), &[]);
        assert_eq!(spec.material, PanelMaterial::Island);
        assert!(matches!(spec.rows.first(), Some(Row::Island(_))));
    }

    #[test]
    fn a_camera_offers_every_phone_that_can_stand_in_as_the_webcam() {
        for devices in rosters() {
            let (spec, targets) = panel(&camera(), &devices);
            let rows = section_items(&spec, "Camera Source");
            assert_eq!(
                labels(&rows),
                devices.iter().map(|d| &*d.name).collect::<Vec<_>>()
            );
            assert_eq!(
                sections(&spec).contains(&"Camera Source"),
                !devices.is_empty()
            );
            for ((row, item), device) in rows.iter().zip(&devices) {
                assert_eq!(item.detail.as_deref(), Some(WEBCAM_LENS));
                assert_eq!(targets[*row], Some(Target::Webcam(device.id)));
            }
        }
    }

    #[test]
    fn the_phone_streaming_as_the_webcam_is_the_chosen_source() {
        let devices = [
            phone(ONEPLUS, "OnePlus 11 5G"),
            running(phone(PIXEL, "Pixel 8"), Feature::Camera),
        ];
        let chip = face(
            Origin::Phone,
            "0202/camera",
            Glyph::Webcam,
            &[Control::Stop],
        );
        let (spec, _) = panel(&chip, &devices);
        let chosen: Vec<_> = section_items(&spec, "Camera Source")
            .iter()
            .map(|(_, item)| item.selected)
            .collect();
        assert_eq!(chosen, [false, true]);
    }

    #[test]
    fn only_a_camera_lists_camera_sources() {
        let [_, _, devices] = rosters();
        let mic = face(Origin::Capture, "microphone", Glyph::Microphone, &[]);
        let (spec, _) = panel(&mic, &devices);
        assert!(sections(&spec).is_empty());
    }
}
