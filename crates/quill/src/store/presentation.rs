//! Keep the desktop profile overlay out of the device settings file.
use super::{CustomTheme, Settings};
use quill_design::preferences::Preferences;
use std::borrow::Cow;

#[derive(Clone, Debug)]
pub(crate) struct DeviceAppearance {
    shared: Preferences,
    // The local editor also accepts very long skip intervals.
    backward: u64,
    forward: u64,
}

impl Settings {
    /// Only the fields shared by the native and browser presentation models.
    /// In particular, device zoom, paths and key bindings stay on this device.
    pub(crate) fn presentation(&self) -> Preferences {
        let mut value = Preferences {
            language: self.language.clone(),
            theme: self.colour_theme.clone(),
            light: self.light_mode,
            contrast: self.high_contrast,
            custom: [self.custom_theme.dark, self.custom_theme.light],
            vision: self.colour_vision.clone(),
            shift_submits: self.shift_submits,
            large_tags: self.large_classification_targets,
            confidence: self.show_confidence,
            reduce_motion: self.reduce_motion,
            ..Preferences::default()
        };
        if (1..=300).contains(&self.playback_backward) {
            value.backward = self.playback_backward as u16;
        }
        if (1..=300).contains(&self.playback_forward) {
            value.forward = self.playback_forward as u16;
        }
        value
    }

    pub(crate) fn apply_presentation(&mut self, value: &Preferences) {
        self.language.clone_from(&value.language);
        self.colour_theme.clone_from(&value.theme);
        self.light_mode = value.light;
        self.high_contrast = value.contrast;
        let [dark, light] = value.custom;
        self.custom_theme = CustomTheme { dark, light };
        self.colour_vision.clone_from(&value.vision);
        self.shift_submits = value.shift_submits;
        self.large_classification_targets = value.large_tags;
        self.show_confidence = value.confidence;
        self.reduce_motion = value.reduce_motion;
        self.playback_backward = value.backward.into();
        self.playback_forward = value.forward.into();
    }

    pub(crate) fn begin_profile(&mut self) {
        if self.device_appearance.is_none() {
            self.device_appearance = Some(Box::new(DeviceAppearance {
                shared: self.presentation(),
                backward: self.playback_backward,
                forward: self.playback_forward,
            }));
        }
    }

    pub(crate) fn end_profile(&mut self) -> bool {
        if let Some(local) = self.device_appearance.take() {
            self.apply_presentation(&local.shared);
            self.playback_backward = local.backward;
            self.playback_forward = local.forward;
            true
        } else {
            false
        }
    }

    pub(super) fn device_settings(&self) -> Cow<'_, Self> {
        if self.device_appearance.is_none() {
            return Cow::Borrowed(self);
        }
        let mut copy = self.clone();
        copy.end_profile();
        Cow::Owned(copy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_is_transient_and_zoom_stays_local() {
        let mut settings = Settings {
            playback_forward: 5000,
            interface_zoom: 120,
            transcript_zoom: Some(175),
            ..Default::default()
        };
        settings.begin_profile();
        let mut p = Preferences {
            theme: "Custom".into(),
            light: true,
            language: "de".into(),
            confidence: true,
            forward: 42,
            ..Default::default()
        };
        p.custom[1][0] = 0x123456;
        settings.apply_presentation(&p);
        settings.begin_profile();
        assert_eq!(settings.presentation(), p);
        assert_eq!(settings.interface_zoom, 120);
        assert_eq!(settings.transcript_zoom, Some(175));
        settings.interface_zoom = 110;
        let disk = settings.device_settings();
        assert!(disk.colour_theme.is_empty());
        assert_eq!(disk.language, "en");
        assert_eq!(disk.playback_forward, 5000);
        assert_eq!(disk.interface_zoom, 110);
        assert!(settings.end_profile());
        assert_eq!(settings.playback_forward, 5000);
        assert!(!settings.light_mode);
        assert_eq!(settings.interface_zoom, 110);
        assert!(!settings.end_profile());
    }
}
